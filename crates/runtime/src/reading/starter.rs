//! Built-ins are ordinary editable Lua templates. Defaults apply only at placement.
use super::{Blueprint, Inputs, NodeTemplate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Learn,
    Clean,
    Estimate,
    Daily,
}

impl Kit {
    pub const ALL: [Self; 4] = [Self::Daily, Self::Learn, Self::Clean, Self::Estimate];

    pub fn label(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Learn => (
                "learn-topic",
                "Learn a topic",
                "Offline sketchbook or live research",
            ),
            Self::Clean => (
                "clean-list",
                "Clean up a list",
                "Offline · Trim, deduplicate and join",
            ),
            Self::Estimate => (
                "estimate-reading",
                "Reading time estimator",
                "Offline · Check a reading budget",
            ),
            Self::Daily => (
                "daily-reading-plan",
                "Daily reading plan",
                "Online · Hacker News and arXiv",
            ),
        }
    }
}

pub type Seed = (NodeTemplate, Inputs);
fn node(
    title: &str,
    description: &str,
    inputs: &[(&str, &str)],
    outputs: &[&str],
    body: &str,
) -> Seed {
    (
        NodeTemplate {
            title: title.into(),
            description: description.into(),
            blueprint: Blueprint {
                inputs: inputs.iter().map(|(k, _)| k.to_string()).collect(),
                outputs: outputs.iter().map(|k| k.to_string()).collect(),
                code: format!("return function(input)\n{}\nend", body.trim()),
            },
        },
        inputs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    )
}

pub fn clean() -> [Seed; 3] {
    [
        node(
            "Split lines",
            "Paste a list, one item per line. Blank lines and surrounding spaces disappear.",
            &[("text", " Apples\nMilk\nApples\n\nBread\n Milk")],
            &["items", "count"],
            r#"
    assert(type(input.text) == "string", "Enter text to split.")
    local items = array()
    for line in input.text:gmatch("[^\r\n]+") do
        local item = line:match("^%s*(.-)%s*$")
        if item ~= "" then table.insert(items,item) end
    end
    return {items=items, count=#items}"#,
        ),
        node(
            "Unique items",
            "Keep the first occurrence of each item. Capitalization matters.",
            &[("items", r#"["Red","Blue","Red"]"#)],
            &["unique", "removed"],
            r#"
    local seen, result = {}, array()
    for _,item in ipairs(input.items) do
        assert(type(item) ~= "table", "Use a list of text, numbers or booleans.")
        if not seen[item] then table.insert(result,item) end
        seen[item] = true
    end
    return {unique=result, removed=#input.items-#result}"#,
        ),
        node(
            "Join text",
            "Join a list with a separator. Try a bullet instead of a comma.",
            &[("items", r#"["Red","Blue"]"#), ("separator", ", ")],
            &["text"],
            "    return {text=table.concat(input.items,input.separator)}",
        ),
    ]
}

pub fn estimate() -> [Seed; 3] {
    [
        node(
            "Count words",
            "Count words separated by spaces or line breaks.",
            &[(
                "text",
                "Sunlight reaches a solar cell and sets electrons in motion.",
            )],
            &["count"],
            r#"
    local count = 0
    for word in input.text:gmatch("%S+") do count=count+1 end
    return {count=count}"#,
        ),
        node(
            "Estimate duration",
            "Round up the time needed to read this many words.",
            &[("words", "450"), ("words_per_minute", "200")],
            &["minutes"],
            r#"
    assert(input.words >= 0 and input.words_per_minute > 0, "Use a nonnegative word count and a positive reading speed.")
    return {minutes=math.ceil(input.words/input.words_per_minute)}"#,
        ),
        node(
            "Compare",
            "Compare two values with ==, !=, <, <=, > or >=.",
            &[("left", "8"), ("operator", "<="), ("right", "10")],
            &["passes"],
            r#"
    local a,b,op = input.left,input.right,input.operator
    local result
    if op == "==" then result = a == b
    elseif op == "!=" then result = a ~= b
    elseif op == "<" then result = a < b
    elseif op == "<=" then result = a <= b
    elseif op == ">" then result = a > b
    elseif op == ">=" then result = a >= b
    else error("Use ==, !=, <, <=, > or >=.") end
    return {passes=result}"#,
        ),
    ]
}

pub const SOLAR: &str = "How do solar panels work?";
pub fn topic() -> Seed {
    node(
        "Enter topic",
        "Edit topic and set mode to live to search Wikipedia, Crossref and DataCite. Sample runs offline.",
        &[("topic", SOLAR), ("mode", "sample")],
        &["collection"],
        include_str!("topic.lua"),
    )
}

pub fn learn() -> Vec<Seed> {
    let mut nodes = vec![topic()];
    for (title, kind) in [
        ("Search articles", "article"),
        ("Search research", "paper"),
        ("Find data", "dataset"),
    ] {
        nodes.push(node(title,"Select matching records from the topic collection.", &[("collection","{}"),("limit","5")], &["items"], &format!(r#"
    assert(type(input.limit) == "number" and input.limit >= 0 and input.limit <= 5 and input.limit == math.floor(input.limit), "Choose a limit from 0 to 5.")
    assert(input.collection.items, "Connect Enter topic to collection.")
    local items = array()
    for _,item in ipairs(input.collection.items) do
        if item.kind == "{kind}" and #items < input.limit then table.insert(items,item) end
    end
    return {{items=items}}"#)));
    }
    nodes.push(node(
        "Combine lists",
        "Append up to three lists in order.",
        &[("a", "[]"), ("b", "[]"), ("c", "[]")],
        &["items", "count"],
        r#"
    local items = array()
    for _,list in ipairs({input.a,input.b,input.c}) do
        for _,item in ipairs(list) do table.insert(items,item) end
    end
    return {items=items,count=#items}"#,
    ));
    nodes.push(node("Rank & deduplicate","Keep distinct sources, alternating articles, papers and datasets by relevance.", &[("items","[]"),("limit","12")], &["sources","removed"], r#"
    assert(input.limit >= 1 and input.limit <= 15 and input.limit == math.floor(input.limit), "Choose 1 to 15 sources.")
    local seen, sources = {},array()
    for rank=1,15 do
        for _,item in ipairs(input.items) do
            local title = item.title:lower():gsub(" %(%d%d%d%d%)$", "")
            if item.rank == rank and not seen[item.url] and not seen[title] and #sources < input.limit then
                table.insert(sources,item)
                seen[item.url],seen[title] = true,true
            end
        end
    end
    return {sources=sources,removed=#input.items-#sources}"#));
    nodes.push(node(
        "Learning brief",
        "Read a short overview, investigate evidence and test your understanding.",
        &[("sources", "[]"), ("level", "Beginner"), ("minutes", "5")],
        &["brief", "citations", "questions"],
        include_str!("brief.lua"),
    ));
    nodes
}

pub fn catalog() -> Vec<Seed> {
    let mut nodes = clean().to_vec();
    nodes.extend(estimate());
    nodes.push(node(
        "Sum numbers",
        "Add the numbers in a list.",
        &[("numbers", "[10,20,30]")],
        &["total", "count"],
        r#"
    local total=0
    for _,n in ipairs(input.numbers) do
        assert(type(n)=="number","Enter a list of numbers.")
        total=total+n
    end
    return {total=total,count=#input.numbers}"#,
    ));
    nodes.push(node(
        "Choose",
        "Return one of two values based on a boolean.",
        &[("condition", "true"), ("yes", "Yes"), ("no", "No")],
        &["result"],
        r#"
    assert(type(input.condition)=="boolean","Use true or false for condition.")
    if input.condition then return {result=input.yes} end
    return {result=input.no}"#,
    ));
    // A single node added outside the connected example should also run.
    let mut research = learn();
    let records = serde_json::json!([
        {"kind":"article","title":"Solar cell basics","url":"https://www.energy.gov/cmei/systems/solar-photovoltaic-cell-basics","summary":"A semiconductor absorbs light and metal contacts collect current.","topic":SOLAR,"status":"Offline sample","rank":1},
        {"kind":"paper","title":"Solar cell efficiency tables (2024)","url":"https://doi.org/10.1002/pip.3831","summary":"The tables compare independently measured efficiencies.","topic":SOLAR,"status":"Offline sample","rank":1},
        {"kind":"dataset","title":"Research-cell efficiency chart","url":"https://www.nlr.gov/pv/cell-efficiency","summary":"Compare confirmed efficiency records across materials.","topic":SOLAR,"status":"Offline sample","rank":1}
    ]);
    for (_, inputs) in &mut research {
        if inputs.contains_key("collection") {
            inputs.insert(
                "collection".into(),
                serde_json::json!({"items":records}).to_string(),
            );
        } else if inputs.contains_key("sources") {
            inputs.insert("sources".into(), records.to_string());
        } else if inputs.contains_key("items") {
            inputs.insert("items".into(), records.to_string());
        }
    }
    nodes.extend(research);
    nodes
}
