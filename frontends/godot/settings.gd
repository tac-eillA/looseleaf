extends Node
## Local preferences, help and session feedback. No graph content is persisted here.

const FILE := "user://godot-settings.json"
const DEFAULTS := {
	"Select": "V", "Draw": "B", "Erase": "E", "Capture": "R", "Pan": "H",
	"Connect": "C", "New note": "N", "Library": "L", "Fit canvas": "F",
	"Focus mode": "", "Canvas outline": "", "Inspector": "", "Start tutorial": "",
}
const PAGES := ["Settings", "Keyboard shortcuts", "Help", "Diagnostics", "Activity"]
const APPEARANCE := ["System", "Light", "Dark"]
const TOUR := [
	["Welcome to Looseleaf", "Sketch an idea, connect cards or run local functions. You can start offline without an account."],
	["What stays on your device", "Save a canvas to keep your work. Activity lasts until you quit. Diagnostics leave out your notes, paths and messages."],
	["Connect your tools", "Use the library to add functions. Open chat to choose a provider and model before sending a request."],
	["Choose a starting point", "Keep your current canvas, explore an example or learn the controls with a guided exercise."],
]

var app
var local := DisplayServer.get_name() != "headless"
var prefs := {"appearance": "System", "home": false, "complete": false, "keys": {}}
var saved := ""
var warning := ""
var applying := false
var history := []
var shade := ColorRect.new()
var panel := PanelContainer.new()
var coach := PanelContainer.new()
var scroll := ScrollContainer.new()
var body := VBoxContainer.new()
var nav := VBoxContainer.new()
var page := ""
var step := 0
var recording := ""
var conflict := ""
var lesson := 0
var mod := "Cmd+" if OS.get_name() == "macOS" else "Ctrl+"

func setup(host) -> void:
	app = host
	set_process(false)
	var layer := CanvasLayer.new()
	layer.layer = 15
	add_child(layer)
	layer.add_child(shade)
	shade.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	shade.hide()
	shade.gui_input.connect(func(event):
		if event is InputEventMouseButton and event.pressed and event.button_index == MOUSE_BUTTON_LEFT:
			close())
	shade.add_child(panel)
	shade.resized.connect(_layout)
	panel.minimum_size_changed.connect(_layout)
	var row := _row(panel)
	row.add_theme_constant_override("separation", 20)
	row.add_child(nav)
	nav.custom_minimum_size.x = 164
	row.add_child(scroll)
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.follow_focus = true
	scroll.add_child(body)
	body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	body.add_theme_constant_override("separation", 12)
	layer.add_child(coach)
	coach.hide()
	coach.set_anchors_and_offsets_preset(Control.PRESET_CENTER_TOP)
	coach.grow_horizontal = Control.GROW_DIRECTION_BOTH
	coach.offset_top = 78
	coach.custom_minimum_size.x = 430
	coach.minimum_size_changed.connect(coach.reset_size)
	if local:
		_load_preferences()
		_apply_appearance()
		_refresh_hints()
		DisplayServer.set_system_theme_change_callback(_system_changed)
		_start.call_deferred()

func _start() -> void:
	for arg in OS.get_cmdline_user_args():
		if arg.begins_with("--starter="):
			return
	if not prefs.complete and warning.is_empty():
		onboarding()
	elif prefs.home:
		app.desk.home()

# Compare before replacing so malformed or concurrently edited files survive.
func _read() -> Variant:
	var dir := DirAccess.open("user://")
	if not dir or dir.is_link(FILE.get_file()):
		return null
	if not FileAccess.file_exists(FILE):
		return ""
	var file := FileAccess.open(FILE, FileAccess.READ)
	if not file or file.get_length() > 8192 or file.get_length() == 0:
		return null
	var raw := file.get_as_text()
	return null if raw.is_empty() else raw

func _load_preferences() -> void:
	var raw = _read()
	if raw == "":
		return
	var data = JSON.parse_string(raw) if raw is String else null
	if not _valid(data):
		warning = "Could not read preferences. Changes will only last for this session."
		record(warning, true)
		return
	prefs = data
	saved = raw

func _valid(data: Variant) -> bool:
	if not data is Dictionary or data.size() != 4 or data.get("appearance") not in APPEARANCE:
		return false
	if not data.get("home") is bool or not data.get("complete") is bool or not data.get("keys") is Dictionary:
		return false
	var used := []
	for title in data.keys:
		var value = data.keys[title]
		if title not in DEFAULTS or not value is String or not _allowed(value):
			return false
	for title in DEFAULTS:
		var key: String = data.keys.get(title, DEFAULTS[title])
		if not key.is_empty():
			if key in used:
				return false
			used.append(key)
	return true

func _save() -> void:
	if not local or not warning.is_empty():
		return
	var encoded := JSON.stringify(prefs)
	if _read() != saved:
		warning = "Preferences changed on disk. Restart to reload them. Changes here are temporary."
	elif encoded != saved:
		var tmp := FILE + "." + str(Time.get_ticks_usec()) + ".tmp"
		var file := FileAccess.open(tmp, FileAccess.WRITE)
		var ok := file != null and file.store_string(encoded)
		if file:
			file.close()
		if ok and DirAccess.rename_absolute(tmp, FILE) == OK:
			saved = encoded
		else:
			if file:
				DirAccess.remove_absolute(tmp)
			warning = "Could not save preferences. Changes will only last for this session."
	if not warning.is_empty():
		record(warning, true)

func _system_changed() -> void:
	if prefs.appearance == "System":
		_apply_appearance()
		_refresh()

func _apply_appearance() -> void:
	var dark: bool = prefs.appearance == "Dark" or (prefs.appearance == "System" and local and DisplayServer.is_dark_mode())
	if dark != app.dark:
		applying = true
		app.toggle_theme()
		applying = false

func theme_changed() -> void:
	if app == null or applying:
		return
	prefs.appearance = "Dark" if app.dark else "Light"
	_save()
	_refresh()

func _preference(name: String, value: Variant) -> void:
	prefs[name] = value
	_save()
	if name == "appearance":
		_apply_appearance()
	_refresh()

func actions() -> Array:
	return [
		["Settings", open], ["Keyboard shortcuts · Remap canvas keys", shortcuts],
		["Help and shortcuts", help], ["Start editor tutorial", tutorial],
		["Replay setup", onboarding], ["Diagnostics", diagnostics], ["Activity", activity],
	]

func open() -> void:
	_show("Settings")

func help() -> void:
	_show("Help")

func shortcuts() -> void:
	_show("Keyboard shortcuts")

func activity() -> void:
	_show("Activity")

func diagnostics() -> void:
	_show("Diagnostics")

func onboarding() -> void:
	step = 0
	_show("Setup")

func is_open() -> bool:
	return shade.visible

func close() -> void:
	if is_open() and page == "Setup" and not prefs.complete:
		prefs.complete = true
		_save()
	shade.hide()
	_stop_lesson()
	recording = ""
	conflict = ""
	page = ""

func _show(title: String) -> void:
	close()
	get_viewport().gui_release_focus()
	page = title
	shade.show()
	_layout()
	_refresh()
	scroll.scroll_vertical = 0

func _layout() -> void:
	panel.size = (shade.size - Vector2(48, 48)).min(Vector2(864, 606))
	panel.position = (shade.size - panel.size) * 0.5

func _clear(parent: Node) -> void:
	for child in parent.get_children():
		parent.remove_child(child)
		child.queue_free()

func _surface(target: PanelContainer, margin: int) -> void:
	target.theme = app.theme
	var style: StyleBoxFlat = app._style(app.surface, 14)
	style.set_content_margin_all(margin)
	style.set_border_width_all(1)
	style.border_color = app.border
	style.shadow_size = 12
	style.shadow_color = Color(0, 0, 0, 0.14)
	target.add_theme_stylebox_override("panel", style)

func _row(parent: Control) -> HBoxContainer:
	var row := HBoxContainer.new()
	parent.add_child(row)
	row.add_theme_constant_override("separation", 8)
	return row

func _label(parent: Control, value: String, size := 14, tint := Color.TRANSPARENT) -> Label:
	var label := Label.new()
	parent.add_child(label)
	label.text = value
	label.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.add_theme_font_size_override("font_size", size)
	label.add_theme_color_override("font_color", app.fg if tint == Color.TRANSPARENT else tint)
	return label

func _button(parent: Control, caption: String, action: Callable, selected := false) -> Button:
	var button := Button.new()
	parent.add_child(button)
	button.text = caption
	button.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	button.custom_minimum_size.y = 34
	button.pressed.connect(action)
	if selected:
		button.add_theme_stylebox_override("normal", app._style(Color("#324b43" if app.dark else "#e3f2ec")))
		button.add_theme_color_override("font_color", app.MINT)
	return button

func _note(text: String) -> void:
	_label(body, text, 13, app.MUTED)

func _link(title: String, detail: String, caption: String, action: Callable) -> void:
	var row := _row(body)
	var stack := VBoxContainer.new()
	stack.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(stack)
	_label(stack, title, 15)
	_label(stack, detail, 13, app.MUTED)
	var button := _button(row, caption, action)
	button.size_flags_vertical = Control.SIZE_SHRINK_CENTER

func _leave(action: Callable) -> void:
	close()
	action.call()

func _refresh() -> void:
	if coach.visible:
		_render_lesson()
	if not is_open():
		return
	shade.color = Color(0.05, 0.07, 0.08, 0.58 if app.dark else 0.34)
	_surface(panel, 20)
	_clear(nav)
	_clear(body)
	nav.add_theme_constant_override("separation", 6)
	_label(nav, "Looseleaf", 19, app.MINT).autowrap_mode = TextServer.AUTOWRAP_OFF
	if page == "Setup":
		for i in TOUR.size():
			_button(nav, ["Welcome", "Privacy", "Tools", "First steps"][i], _tour_step.bind(i), i == step)
	else:
		for title in PAGES:
			_button(nav, title, _show.bind(title), title == page).alignment = HORIZONTAL_ALIGNMENT_LEFT
	var spacer := Control.new()
	spacer.size_flags_vertical = Control.SIZE_EXPAND_FILL
	nav.add_child(spacer)
	_button(nav, "Skip setup" if page == "Setup" else "Close   Esc", close)
	_label(body, TOUR[step][0] if page == "Setup" else ("Help and shortcuts" if page == "Help" else page), 22)
	if warning:
		_label(body, warning, 13, _danger())
	match page:
		"Settings":
			_note("Appearance, startup and shortcut choices are saved on this device.")
			_preferences()
			body.add_child(HSeparator.new())
			_link("Keyboard shortcuts", "Change canvas keys or restore their defaults.", "Edit shortcuts", shortcuts)
			_link("Diagnostics", "Check local storage and runtime information.", "Check now", diagnostics)
			_link("Replay setup", "Review privacy, tools and first steps.", "Start setup", onboarding)
			_link("Workspace", "Manage canvases and local drafts.", "Open workspace", _leave.bind(app.workspace))
			_link("Chat", "Choose a provider and model.", "Open chat", _leave.bind(app.chat))
			_link("Speech recognition", "Choose a speech model or import audio.", "Dictate", _leave.bind(app.media.open))
			_link("Automation", "Review permissions and jobs for this canvas.", "Review", _leave.bind(app.automation.open))
		"Setup": _setup_page()
		"Help": _help_page()
		"Keyboard shortcuts": _keys_page()
		"Diagnostics": _diagnostics_page()
		"Activity": _activity_page()

func _danger() -> Color:
	return Color("#ffb8ab" if app.dark else "#af352c")

func _preferences() -> void:
	var row := _row(body)
	_label(row, "Appearance")
	for mode in APPEARANCE:
		_button(row, mode, _preference.bind("appearance", mode), prefs.appearance == mode)
	row = _row(body)
	_label(row, "Open on launch")
	for home in [false, true]:
		_button(row, "Home" if home else "Canvas", _preference.bind("home", home), prefs.home == home)

func _tour_step(index: int) -> void:
	step = index
	_refresh()
	scroll.scroll_vertical = 0

func _setup_page() -> void:
	_note(TOUR[step][1])
	body.add_child(HSeparator.new())
	match step:
		0: _preferences()
		1:
			_label(body, "Working offline", 16, app.MINT)
			_note("Draw, arrange notes and edit connections locally. Use a trusted folder for project work.")
			_label(body, "Before you send", 16, app.MINT)
			_note("Remote agents can receive project context. Review requests before sending and check external sources before running a canvas.")
		2:
			var checks := _checks()
			for name in ["pi", "codex", "claude", "opencode", "ffmpeg", "whisper-cli"]:
				if checks.has(name):
					_pair(name, checks[name])
			_note("These checks look for tools on this device. They do not run them or check sign-in.")
			_link("Assistant", "Finish setup and choose a model.", "Open chat", _leave.bind(app.chat))
			_link("Speech recognition", "Finish setup and choose a local model.", "Dictate", _leave.bind(app.media.open))
		3:
			_link("Organize a canvas", "Practice moving cards and zooming.", "Start tutorial", tutorial)
			_link("Canvases and examples", "Browse starting points and recent files.", "Open Home", _leave.bind(app.desk.home))
	var row := _row(body)
	if step > 0:
		_button(row, "Back", _tour_step.bind(step - 1))
	_label(row, "Step %d of %d" % [step + 1, TOUR.size()], 13, app.MUTED)
	if step + 1 < TOUR.size():
		_button(row, "Continue", _tour_step.bind(step + 1), true)
	else:
		_button(row, "Use current canvas", close, true)

func _help_page() -> void:
	_link("Organize a canvas", "Practice selecting, moving and framing cards.", "Start tutorial", tutorial)
	_link("Canvas shortcuts", "Assign keys to tools and commands.", "Edit shortcuts", shortcuts)
	_link("Run a function offline", "Add a local function, edit its inputs and run the canvas.", "Open library", _leave.bind(app.library))
	_note("Double-click a card to edit it. Drag with Space held to pan, or scroll to zoom. Tap Space for the tool wheel.")
	body.add_child(HSeparator.new())
	_label(body, "In Looseleaf", 16, app.MINT)
	for item in [["Commands", mod + "K"], ["Settings", mod + ","], ["Help", "F1"], ["New canvas", mod + "N"],
			["Open canvas", mod + "O"], ["Save as", mod + "S"], ["Run canvas", mod + "Enter"],
			["Undo / redo", mod + "Z / " + mod + "Shift+Z"], ["Close or cancel", "Esc"], ["Fit canvas", "0"],
			["Select all", mod + "A"], ["Copy / paste", mod + "C / " + mod + "V"],
			["Duplicate", mod + "D"], ["Delete selection", "Delete / Backspace"],
			["Group / ungroup", mod + "G / " + mod + "Shift+G"], ["Fold or expand frame", "H"],
			["Grid snapping / guides", "G / Shift+G"], ["Minimap", "M"],
			["Add bookmark", "P"], ["Next / previous bookmark", "J / Shift+J"]]:
		_pair(item[0], item[1])
	_label(body, "On the canvas", 16, app.MINT)
	for title in DEFAULTS:
		if hint(title):
			_pair(title, hint(title))

func _pair(title: String, detail: String) -> void:
	var row := _row(body)
	_label(row, title)
	_label(row, detail, 14, app.MUTED).horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT

func hint(title: String) -> String:
	if title == "Pen":
		title = "Draw"
	elif title == "Capture canvas region":
		title = "Capture"
	return prefs.keys.get(title, DEFAULTS.get(title, ""))

func _allowed(key: String) -> bool:
	var base := key.trim_prefix("Shift+")
	return base.length() == 1 and "ABCDEFGHIJKLMNOPQRSTUVWXYZ123456789".contains(base) and base not in ["G", "J", "P", "M"]

func stroke(event: InputEventKey) -> String:
	if event.ctrl_pressed or event.meta_pressed or event.alt_pressed:
		return ""
	return ("Shift+" if event.shift_pressed else "") + OS.get_keycode_string(event.keycode)

func _keys_page() -> void:
	_note("Choose a shortcut, then press a letter or number with optional Shift. Esc cancels. Navigation and app shortcuts are reserved.")
	var row := _row(body)
	_button(row, "View fixed shortcuts", help)
	_button(row, "Restore defaults", _reset)
	for title in DEFAULTS:
		row = _row(body)
		var active: bool = title == recording
		if active and conflict:
			_label(row, title + "  ·  " + conflict, 13, _danger())
		else:
			_label(row, title, 14, app.MINT if active else app.fg)
		var key: String = hint(title)
		var button := _button(row, "Press a key…" if active else (key if key else "Set key"), _listen.bind(title), active)
		button.custom_minimum_size.x = 118

func _listen(title: String) -> void:
	recording = "" if recording == title else title
	conflict = ""
	_refresh()

func _refresh_hints() -> void:
	if app.has_method("refresh_shortcuts"):
		app.refresh_shortcuts()

func _reset() -> void:
	prefs.keys.clear()
	_save()
	_refresh_hints()
	_listen("")

func _assign(event: InputEventKey) -> void:
	if event.keycode == KEY_ESCAPE:
		_listen("")
		return
	if event.keycode in [KEY_SHIFT, KEY_CTRL, KEY_META, KEY_ALT]:
		return
	var binding := stroke(event)
	if not _allowed(binding):
		conflict = "Reserved key. Choose another letter or number."
		_refresh()
		return
	for title in DEFAULTS:
		if title != recording and hint(title) == binding:
			conflict = "%s already uses %s. Choose another key." % [title, binding]
			_refresh()
			return
	if binding == DEFAULTS[recording]:
		prefs.keys.erase(recording)
	else:
		prefs.keys[recording] = binding
	_save()
	_refresh_hints()
	_listen("")

# Intercept recording before button accelerators, and isolate modal input from
# canvas handlers while leaving standard Tab, Enter and arrow navigation intact.
func _input(event: InputEvent) -> void:
	if not is_open() or not event is InputEventKey or not event.pressed:
		return
	if event.keycode == KEY_TAB and not recording:
		var buttons := panel.find_children("*", "Button", true, false).filter(func(button): return not button.disabled)
		var index := buttons.find(get_viewport().gui_get_focus_owner())
		var next := maxi(0, index) - 1 if event.shift_pressed else index + 1
		buttons[posmod(next, buttons.size())].grab_focus()
		get_viewport().set_input_as_handled()
	elif recording or event.keycode in [KEY_ESCAPE, KEY_F1] or event.is_command_or_control_pressed():
		handle_key(event)
		get_viewport().set_input_as_handled()

func _unhandled_key_input(event: InputEvent) -> void:
	if is_open():
		get_viewport().set_input_as_handled()

func handle_key(event: InputEventKey) -> bool:
	if event.echo or not event.pressed:
		return false
	if recording:
		_assign(event)
		return true
	if event.keycode == KEY_ESCAPE and (is_open() or coach.visible):
		close()
		return true
	if event.keycode == KEY_F1 and not event.get_modifiers_mask():
		help()
		return true
	if event.keycode == KEY_COMMA and event.is_command_or_control_pressed() and not event.shift_pressed and not event.alt_pressed:
		open()
		return true
	if is_open():
		return true
	if prefs.keys.is_empty() or app.media.is_open() or app.automation.is_open():
		return false
	var key := stroke(event)
	if not key:
		return false
	for title in prefs.keys:
		if prefs.keys[title] == key:
			match title:
				"Select": app._choose("select")
				"Draw": app._choose("ink")
				"Erase": app._choose("erase")
				"Pan": app._choose("pan")
				"Connect": app._choose("connect")
				"Capture": app.capture()
				"New note": app._edit({})
				"Fit canvas": app.canvas.fit()
				"Library": app.library()
				"Focus mode": app._focus_mode()
				"Canvas outline": app.outline()
				"Inspector": app.inspect_panel()
				"Start tutorial": tutorial()
			return true
	# The host handles unchanged defaults. Suppress only displaced bindings.
	for title in prefs.keys:
		if DEFAULTS[title] == key.trim_prefix("Shift+"):
			return true
	return false

func record(text: String, error: bool) -> void:
	history.push_front([Time.get_time_string_from_system(), error, text.left(1024) + ("…" if text.length() > 1024 else "")])
	if history.size() > 48:
		history.pop_back()
	if page == "Activity":
		_refresh()

func _clear_activity() -> void:
	history.clear()
	_refresh()

func _activity_page() -> void:
	_note("The latest 48 messages stay in memory until you quit. They can include project paths and provider errors.")
	if history.is_empty():
		_note("No messages yet.")
		return
	_button(body, "Clear activity", _clear_activity)
	for item in history:
		body.add_child(HSeparator.new())
		_label(body, ("Error" if item[1] else "Update") + "   ·   " + item[0], 12, _danger() if item[1] else app.MINT)
		_label(body, item[2], 13)

func _checks() -> Dictionary:
	var storage := "Session only"
	if local:
		storage = "Found" if DirAccess.dir_exists_absolute("user://") else "Unavailable"
	var checks := {
		"Godot": Engine.get_version_info().string,
		"Platform": OS.get_name(),
		"Display": DisplayServer.get_name(),
		"Canvas bridge": "Loaded" if ClassDB.class_exists("LooseleafGraph") else "Unavailable",
		"App data folder": storage,
		"Preferences": "Session only" if warning or not local else ("Saved" if saved else "Defaults"),
	}
	if local:
		for tool in ["ffmpeg", "whisper-cli"]:
			checks[tool] = "Found" if app.media._tool(tool) else "Not found"
		for name in ["pi", "codex", "claude", "opencode"]:
			checks[name] = "Found on PATH" if _installed(name) else "Not found on PATH"
	return checks

# Check file presence only. Never start a provider, access a mic or probe a server.
func _installed(name: String) -> bool:
	var windows := OS.get_name() == "Windows"
	for folder in OS.get_environment("PATH").split(";" if windows else ":", false):
		if not folder.is_absolute_path():
			continue
		for suffix in ([".exe", ".cmd", ".bat"] if windows else [""]):
			if FileAccess.file_exists(folder.path_join(name + suffix)):
				return true
	return false

func _diagnostics_page() -> void:
	_note("Local checks only. The report contains these values and omits file paths, canvas contents and activity.")
	var checks := _checks()
	var report := "Looseleaf diagnostics\n"
	for key in checks:
		_pair(key, checks[key])
		report += "%s: %s\n" % [key, checks[key]]
	var row := _row(body)
	_button(row, "Refresh", _refresh)
	var copy := _button(row, "Copy report", _copy.bind(report))
	copy.disabled = not local or not DisplayServer.has_feature(DisplayServer.FEATURE_CLIPBOARD)
	_note("Provider detection checks file names only. Sign-in and device access are not tested.")

func _copy(report: String) -> void:
	if local:
		DisplayServer.clipboard_set(report)
		_note("Report copied.")

func tutorial() -> void:
	close()
	app._close_panels()
	app._choose("select")
	app.canvas.select_node("")
	lesson = 0
	coach.show()
	_render_lesson()
	set_process(true)
	if not app.canvas.zoom_changed.is_connected(_zoomed):
		app.canvas.zoom_changed.connect(_zoomed)

func _stop_lesson() -> void:
	coach.hide()
	set_process(false)

func _process(_delta: float) -> void:
	if coach.visible and lesson == 0 and app.canvas.selected_id() != "":
		lesson = 1
		_render_lesson()

func changed(op: String) -> void:
	if not coach.visible:
		return
	if op in ["new", "open", "demo"]:
		_stop_lesson()
	elif op in ["move", "move_selection"] and lesson <= 1:
		lesson = 2
		_render_lesson()

func _zoomed(_value: float) -> void:
	if coach.visible and lesson == 2:
		lesson = 3
		_render_lesson()

func _render_lesson() -> void:
	_surface(coach, 12)
	_clear(coach)
	var row := _row(coach)
	var stack := VBoxContainer.new()
	stack.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(stack)
	_label(stack, ["1 / 3    Select a card", "2 / 3    Move a card", "3 / 3    Change your view", "Tutorial complete"][lesson], 14, app.MINT)
	_label(stack, [
		"Click a card. On an empty canvas, press %s to add a note." % hint("New note"),
		"Drag the card to a new spot. Use %sZ to undo the move." % mod,
		"Scroll to zoom or press %s to fit the canvas." % hint("Fit canvas"),
		"Press F1 for help and keyboard shortcuts.",
	][lesson], 13)
	_button(row, "Done" if lesson == 3 else "Exit", _stop_lesson)
	coach.reset_size()
