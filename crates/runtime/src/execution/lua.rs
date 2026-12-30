//! One node, in a fresh LuaJIT VM inside the execution worker. The parent
//! process also enforces a wall deadline, including time in native libraries.

use std::{cell::Cell, collections::BTreeMap, ffi::c_void};

use mlua::{
    ChunkMode, Error, HookTriggers, Lua, LuaOptions, MultiValue, Result as LuaResult, StdLib,
    Table, Value, VmState,
};
use serde_json::Value as Json;

use crate::graph::Blueprint;

type Ports = BTreeMap<String, Json>;

const MAX_BYTES: usize = 64 * 1024;
const MAX_VALUES: usize = 4096;
const MAX_DEPTH: usize = 24;
const MAX_MEMORY: usize = 8 * 1024 * 1024;
const INSTRUCTIONS: u32 = 1_000_000;
const HOOK_STEP: u32 = 1000;
const MAX_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(super) fn evaluate(definition: &Blueprint, inputs: &Ports) -> Result<Ports, String> {
    definition.validate().map_err(|e| e.to_string())?;
    check_ports(&definition.inputs, inputs, "input")?;
    let outputs = run(definition, inputs).map_err(|error| {
        // Untrusted error() messages can be as large as the VM heap.
        error.to_string().chars().take(1024).collect::<String>()
    })?;
    check_ports(&definition.outputs, &outputs, "output")?;
    Ok(outputs)
}

fn check_ports(names: &[String], values: &Ports, side: &str) -> Result<(), String> {
    for name in names {
        if !values.contains_key(name) {
            return Err(format!("Missing {side} “{name}”."));
        }
    }
    if values.len() != names.len() {
        return Err(format!("Only declared {side} names are allowed."));
    }
    Ok(())
}

fn check_size(ports: &Ports) -> LuaResult<()> {
    // Called after the traversal budget has bounded any intermediate allocation.
    if serde_json::to_vec(ports).map_err(Error::external)?.len() > MAX_BYTES {
        return Err(Error::runtime("Node data exceeds 64 KiB of JSON."));
    }
    Ok(())
}

fn run(definition: &Blueprint, inputs: &Ports) -> LuaResult<Ports> {
    let lua = new_vm()?;
    // Distinguish an incoming empty JSON array from an object. The marker
    // carries no methods and is inaccessible to the node.
    let array_marker = lua.create_table()?;
    // Preserve the array type even when a filter returns no matches.
    let marker = array_marker.clone();
    lua.globals().set(
        "array",
        lua.create_function(move |lua, ()| {
            let list = lua.create_table()?;
            list.set_metatable(Some(marker.clone()))?;
            Ok(list)
        })?,
    )?;
    let input = lua.create_table()?;
    let mut budget = Budget::default();
    for (key, value) in inputs {
        input.raw_set(key.as_str(), budget.encode(&lua, value, &array_marker, 0)?)?;
    }
    check_size(inputs)?;

    // call (unlike eval) never retries source as an expression.
    let mut chunk = lua
        .load(&definition.code)
        .set_name("node")
        .set_mode(ChunkMode::Text)
        .call::<MultiValue>(())?;
    let (Some(Value::Function(function)), true) = (chunk.pop_front(), chunk.is_empty()) else {
        return Err(Error::runtime("The source must return one node function."));
    };
    let mut result = function.call::<MultiValue>(input)?;
    let (Some(Value::Table(table)), true) = (result.pop_front(), result.is_empty()) else {
        return Err(Error::runtime("Return one table keyed by output name."));
    };

    let mut outputs = Ports::new();
    let mut budget = Budget::default();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let Value::String(key) = key else {
            return Err(Error::runtime("Output names must be strings."));
        };
        let key = key.to_str()?;
        if !definition.outputs.iter().any(|name| **name == *key) {
            return Err(Error::runtime(
                "The function returned an undeclared output.",
            ));
        }
        outputs.insert(key.to_owned(), budget.decode(value, &array_marker)?);
    }
    check_size(&outputs)?;
    Ok(outputs)
}

fn subset(lua: &Lua, source: Table, names: &str) -> LuaResult<Table> {
    let subset = lua.create_table()?;
    for name in names.split_ascii_whitespace() {
        subset.raw_set(name, source.raw_get::<Value>(name)?)?;
    }
    Ok(subset)
}

fn new_vm() -> LuaResult<Lua> {
    let libs = StdLib::JIT | StdLib::STRING | StdLib::TABLE | StdLib::BIT | StdLib::MATH;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    lua.set_memory_limit(MAX_MEMORY)?;
    // Compiled LuaJIT traces can skip instruction hooks. Only this trusted
    // setup sees jit. No pcall, xpcall or coroutines can intercept the limit.
    lua.load("jit.off()").exec()?;
    let globals = lua.globals();
    let env = subset(
        &lua,
        globals.clone(),
        "assert error ipairs next pairs select tonumber tostring type unpack",
    )?;
    for (name, fields) in [
        (
            "math",
            "abs acos asin atan atan2 ceil cos cosh deg exp floor fmod frexp huge ldexp log log10 max min modf pi pow rad sin sinh sqrt tan tanh",
        ),
        (
            "string",
            "byte char find format gmatch gsub len lower match rep reverse sub upper",
        ),
        ("table", "concat insert remove sort"),
        (
            "bit",
            "arshift band bnot bor bswap bxor lshift rol ror rshift tobit tohex",
        ),
    ] {
        env.raw_set(name, subset(&lua, globals.raw_get(name)?, fields)?)?;
    }
    // String methods otherwise expose the original full library via ("").dump.
    let methods = lua.create_table()?;
    methods.raw_set("__index", env.raw_get::<Table>("string")?)?;
    lua.set_type_metatable::<mlua::String>(Some(methods));
    lua.set_globals(env)?;
    let instructions = Cell::new(0);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_STEP),
        move |_, _| {
            instructions.set(instructions.get() + HOOK_STEP);
            if instructions.get() >= INSTRUCTIONS {
                return Err(Error::runtime("Node instruction limit exceeded."));
            }
            Ok(VmState::Continue)
        },
    )?;
    Ok(lua)
}

// Charge values and strings on every visit, even for shared subtrees, before
// copying any data from the VM. Only tables on the active path are cycles.
#[derive(Default)]
struct Budget {
    values: usize,
    bytes: usize,
    path: Vec<*const c_void>,
}

impl Budget {
    fn visit(&mut self, depth: usize) -> LuaResult<()> {
        self.values += 1;
        if self.values > MAX_VALUES || depth > MAX_DEPTH {
            return Err(Error::runtime(
                "Node data exceeds 4096 values or 24 nested levels.",
            ));
        }
        Ok(())
    }

    fn text(&mut self, len: usize) -> LuaResult<()> {
        self.bytes = self.bytes.saturating_add(len);
        if self.bytes > MAX_BYTES {
            return Err(Error::runtime("Node data exceeds 64 KiB."));
        }
        Ok(())
    }

    fn encode(
        &mut self,
        lua: &Lua,
        value: &Json,
        marker: &Table,
        depth: usize,
    ) -> LuaResult<Value> {
        self.visit(depth)?;
        Ok(match value {
            Json::Null => return Err(Error::runtime("Lua node inputs cannot contain null.")),
            Json::Bool(b) => Value::Boolean(*b),
            Json::Number(n) => {
                let n = n
                    .as_f64()
                    .ok_or_else(|| Error::runtime("Invalid JSON number."))?;
                check_number(n)?;
                Value::Number(n)
            }
            Json::String(s) => {
                self.text(s.len())?;
                Value::String(lua.create_string(s)?)
            }
            Json::Array(values) => {
                let table = lua.create_table()?;
                table.set_metatable(Some(marker.clone()))?;
                for (index, value) in values.iter().enumerate() {
                    table.raw_set(index + 1, self.encode(lua, value, marker, depth + 1)?)?;
                }
                Value::Table(table)
            }
            Json::Object(fields) => {
                let table = lua.create_table()?;
                for (key, value) in fields {
                    self.text(key.len())?;
                    table.raw_set(key.as_str(), self.encode(lua, value, marker, depth + 1)?)?;
                }
                Value::Table(table)
            }
        })
    }

    fn decode(&mut self, value: Value, marker: &Table) -> LuaResult<Json> {
        self.visit(self.path.len())?;
        Ok(match value {
            Value::Boolean(b) => Json::Bool(b),
            Value::Integer(n) => {
                check_number(n as f64)?;
                Json::from(n)
            }
            Value::Number(n) => {
                check_number(n)?;
                Json::from(n)
            }
            Value::String(s) => {
                self.text(s.as_bytes().len())?;
                Json::String(s.to_str()?.to_owned())
            }
            Value::Table(table) => {
                if self.path.contains(&table.to_pointer()) {
                    return Err(Error::runtime("Node outputs cannot contain cycles."));
                }
                self.path.push(table.to_pointer());
                let result = self.decode_table(table, marker)?;
                self.path.pop();
                result
            }
            _ => {
                return Err(Error::runtime(
                    "Outputs must be JSON strings, numbers, booleans, arrays or objects.",
                ));
            }
        })
    }

    fn decode_table(&mut self, table: Table, marker: &Table) -> LuaResult<Json> {
        let mut fields = serde_json::Map::new();
        let mut items = BTreeMap::new();
        for pair in table.pairs::<Value, Value>() {
            let (key, value) = pair?;
            match key {
                Value::Integer(i) if fields.is_empty() && i > 0 => {
                    items.insert(i, self.decode(value, marker)?);
                }
                Value::String(s) if items.is_empty() => {
                    self.text(s.as_bytes().len())?;
                    fields.insert(s.to_str()?.to_owned(), self.decode(value, marker)?);
                }
                _ => {
                    return Err(Error::runtime(
                        "Use string object keys or consecutive array indices starting at 1.",
                    ));
                }
            }
        }
        if let Some((&last, _)) = items.last_key_value() {
            if last != items.len() as mlua::Integer {
                return Err(Error::runtime("Output arrays cannot have gaps."));
            }
            return Ok(Json::Array(items.into_values().collect()));
        }
        if fields.is_empty() && table.metatable().as_ref() == Some(marker) {
            return Ok(Json::Array(Vec::new()));
        }
        Ok(Json::Object(fields))
    }
}

fn check_number(number: f64) -> LuaResult<()> {
    if !number.is_finite() || (number.fract() == 0.0 && number.abs() > MAX_INTEGER) {
        return Err(Error::runtime(
            "Use finite numbers and integers within the exact 53-bit range.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(body: &str) -> Blueprint {
        Blueprint {
            inputs: vec!["x".into()],
            outputs: vec!["y".into()],
            code: format!("return function(input) {body} end"),
        }
    }

    fn execute(body: &str, x: Json) -> Result<Json, String> {
        let values = evaluate(&node(body), &Ports::from([("x".into(), x)]))?;
        Ok(values["y"].clone())
    }

    #[test]
    fn supports_pure_libraries_and_fresh_state() {
        let body = r#"
            assert(leaked == nil)
            leaked = true
            local items = {}
            for i,n in ipairs(input.x) do
                table.insert(items, math.floor(n))
            end
            table.sort(items)
            return { y = { joined = ("a" .. table.concat(items, "-")):upper(),
                           mask = bit.band(7, 3) } }
        "#;
        for _ in 0..2 {
            assert_eq!(
                execute(body, json!([3.2, 1.1])).unwrap(),
                json!({"joined":"A1-3", "mask":3})
            );
        }
    }

    #[test]
    fn nested_data_round_trips_and_shared_tables_are_bounded() {
        let x =
            json!({"message":"hello 🦀","entries":[true, false, -3, 0.5, {}, [], [1,2]], "":"ok"});
        assert_eq!(execute("return {y = input.x}", x.clone()).unwrap(), x);
        assert_eq!(
            execute("return {y = {input.x, input.x}}", json!([1, 2])).unwrap(),
            json!([[1, 2], [1, 2]])
        );
        assert!(
            execute(
                "local t = {}; for i=1,20 do t={t,t} end; return {y=t}",
                json!(1)
            )
            .unwrap_err()
            .contains("4096")
        );
        assert!(
            execute("local t = {}; t[1] = t; return {y=t}", json!(1))
                .unwrap_err()
                .contains("cycles")
        );
    }

    #[test]
    fn no_file_process_module_debug_or_environment_access() {
        let code = r#"
            assert(_G == nil and debug == nil and os == nil and io == nil)
            assert(ffi == nil and package == nil and require == nil and jit == nil)
            assert(dofile == nil and loadfile == nil and loadstring == nil and load == nil)
            assert(getfenv == nil and setfenv == nil and getmetatable == nil and setmetatable == nil)
            assert(pcall == nil and xpcall == nil and coroutine == nil and collectgarbage == nil)
            assert(newproxy == nil and print == nil and module == nil and string.dump == nil)
            assert(("text").dump == nil and math.random == nil)
            return {y=true}
        "#;
        assert_eq!(execute(code, json!(0)).unwrap(), json!(true));
        assert!(execute("return {y = os.getenv('HOME')}", json!(0)).is_err());
        let mut binary = node("");
        binary.code = "\u{1b}LJ\x02xyz".into();
        assert!(evaluate(&binary, &Ports::from([("x".into(), json!(0))])).is_err());
    }

    #[test]
    fn instruction_limit_applies_to_function_and_initialization() {
        let mut definition = node("while true do end");
        for code in [definition.code.clone(), "while true do end".to_owned()] {
            definition.code = code;
            let error = evaluate(&definition, &Ports::from([("x".into(), json!(1))])).unwrap_err();
            assert!(error.contains("instruction limit"), "{error}");
        }
    }

    #[test]
    fn memory_limit_and_error_lengths_are_bounded() {
        let err = execute("return {y = string.rep('x', 16777216)}", json!(1)).unwrap_err();
        assert!(err.to_lowercase().contains("memory"), "{err}");
        let err = execute("error(string.rep('x', 8192))", json!(1)).unwrap_err();
        assert!(err.len() <= 1024);
    }

    #[test]
    fn requires_declared_ports_and_one_returned_table() {
        let definition = node("return {y=true}");
        assert!(evaluate(&definition, &Ports::new()).is_err());
        assert!(
            evaluate(
                &definition,
                &Ports::from([("x".into(), json!(1)), ("extra".into(), json!(2))])
            )
            .is_err()
        );
        for code in [
            "return {}",
            "return {y=true, extra=1}",
            "return {y=1}, 2",
            "return false",
            "return {42}",
        ] {
            assert!(execute(code, json!(1)).is_err(), "{code}");
        }
        let empty = Blueprint {
            inputs: vec![],
            outputs: vec![],
            code: "return function(input) return {} end".into(),
        };
        assert_eq!(evaluate(&empty, &Ports::new()).unwrap(), Ports::new());
    }

    #[test]
    fn rejects_non_json_values_invalid_keys_and_imprecise_numbers() {
        for expr in [
            "nil",
            "0/0",
            "math.huge",
            "9007199254740992",
            "string.char(255)",
            "function() end",
            "{[2]=1}",
            "{[0]=1}",
            "{[false]=1}",
            "{1, label='x'}",
        ] {
            assert!(
                execute(&format!("return {{y = {expr}}}"), json!(0)).is_err(),
                "{expr}"
            );
        }
        for x in [json!({"nested": null}), json!(9_007_199_254_740_993u64)] {
            assert!(execute("return {y=true}", x).is_err());
        }
    }

    #[test]
    fn enforces_depth_value_and_serialized_byte_limits_in_both_directions() {
        let mut deep = json!(true);
        for _ in 0..=MAX_DEPTH {
            deep = Json::Array(vec![deep]);
        }
        for x in [
            deep,
            Json::Array(vec![json!(0); MAX_VALUES]),
            json!("\n".repeat(MAX_BYTES / 2)),
        ] {
            assert!(execute("return {y=true}", x).is_err());
        }
        for code in [
            "local t = {}; for i=1,30 do t={t} end; return {y=t}",
            "return {y=string.rep(string.char(10), 33000)}",
            "local s=string.rep('x', 35000); return {y={s,s}}",
        ] {
            assert!(execute(code, json!(1)).is_err(), "{code}");
        }
    }
}
