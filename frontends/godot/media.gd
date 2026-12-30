extends Node
## Local capture and review. Opening the panel never starts a device or a process.

const LIMIT := 180
const MAX_TRANSCRIPT := 256 * 1024
const FORMATS := {"wav":"wav", "flac":"flac", "mp3":"mp3", "ogg":"ogg", "opus":"ogg", "m4a":"mov", "aac":"aac", "webm":"matroska"}
var app
var panel := PanelContainer.new()
var voice := VBoxContainer.new()
var screen := VBoxContainer.new()
var picker := FileDialog.new()
var transcript := TextEdit.new()
var preview := TextureRect.new()
var status := Label.new()
var status_error := false
var capture_button: Button
var capture_tool := ""
var mic: Button
var windows_device: LineEdit
var model_button: Button
var cancel: Button
var tabs: Array[Button] = []
var idle_controls: Array[Button] = []
var model := ""
var picking := ""
var scratch: DirAccess
var process_info := {}
var stage := ""
var started := 0

func setup(host) -> void:
	app = host
	set_process(false)
	var layer := CanvasLayer.new()
	layer.layer = 5
	add_child(layer)
	layer.add_child(panel)
	panel.hide()
	panel.theme = app.theme
	app.theme.changed.connect(_colors, CONNECT_DEFERRED)
	panel.set_anchors_and_offsets_preset(Control.PRESET_RIGHT_WIDE)
	panel.offset_left = -452
	panel.offset_right = -16
	panel.offset_top = 78
	panel.offset_bottom = -54
	panel.mouse_force_pass_scroll_events = false
	var stack := VBoxContainer.new()
	stack.add_theme_constant_override("separation", 10)
	panel.add_child(stack)
	var header := _row(stack)
	tabs.append(_button(header, "Dictate", _tab.bind(false), "mic"))
	tabs.append(_button(header, "Screenshot", _tab.bind(true), "image"))
	_button(header, "×", close).tooltip_text = "Close and cancel capture  ·  Esc"
	var scroll := ScrollContainer.new()
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	stack.add_child(scroll)
	var pages := VBoxContainer.new()
	pages.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	pages.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.add_child(pages)
	for page in [voice, screen]:
		page.add_theme_constant_override("separation", 10)
		page.size_flags_vertical = Control.SIZE_EXPAND_FILL
		pages.add_child(page)
	_hint(voice, "Use a local whisper.cpp model (.bin). Audio stays on this device. Recording stops after 3 minutes.")
	model_button = _button(voice, "Choose model…", _pick.bind("model"))
	model_button.clip_text = true
	idle_controls.append(model_button)
	var configured := OS.get_environment("LOOSELEAF_WHISPER_MODEL")
	if configured.is_absolute_path():
		_set_model(configured)
	if OS.get_name() == "Windows":
		windows_device = LineEdit.new()
		windows_device.placeholder_text = "Microphone name from Windows Sound settings"
		voice.add_child(windows_device)
	var source := _row(voice)
	mic = _button(source, "Record mic", _record)
	idle_controls.append(_button(source, "Import audio…", _pick.bind("audio")))
	transcript.placeholder_text = "Dictate, import audio or type here…"
	transcript.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	transcript.custom_minimum_size.y = 115
	transcript.size_flags_vertical = Control.SIZE_EXPAND_FILL
	voice.add_child(transcript)
	var apply := _row(voice)
	idle_controls.append(_button(apply, "New note", _send_note))
	idle_controls.append(_button(apply, "Add to Ask draft", _send_draft))
	idle_controls.append(_button(apply, "Clear", transcript.clear))
	_hint(screen, "Switch windows during the 3-second countdown to show what you want to capture. Review before attaching.")
	var inputs := _row(screen)
	capture_button = _button(inputs, "Capture display", _capture)
	idle_controls.append(capture_button)
	idle_controls.append(_button(inputs, "Import image…", _pick.bind("image")))
	preview.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	preview.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	preview.custom_minimum_size.y = 135
	preview.size_flags_vertical = Control.SIZE_EXPAND_FILL
	screen.add_child(preview)
	var attach := _row(screen)
	idle_controls.append(_button(attach, "New note", _attach.bind(true)))
	idle_controls.append(_button(attach, "Attach to selection", _attach.bind(false)))
	idle_controls.append(_button(attach, "Discard", _discard))
	status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	status.add_theme_font_size_override("font_size", 13)
	stack.add_child(status)
	cancel = _button(stack, "Cancel", _cancel)
	cancel.hide()
	picker.theme = app.theme
	picker.access = FileDialog.ACCESS_FILESYSTEM
	picker.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	add_child(picker)
	picker.file_selected.connect(_picked)

func _row(parent: Control) -> HBoxContainer:
	var row := HBoxContainer.new()
	parent.add_child(row)
	return row

func _hint(parent: Control, message: String) -> void:
	var label := Label.new()
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	label.text = message
	label.add_theme_font_size_override("font_size", 13)
	parent.add_child(label)

func _button(parent: Control, caption: String, action: Callable, icon := "") -> Button:
	var button := Button.new()
	button.text = caption
	if icon:
		button.icon = app.icon(icon)
		button.add_theme_constant_override("icon_max_width", 16)
	if caption != "×":
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	button.pressed.connect(action)
	parent.add_child(button)
	return button

func actions() -> Array:
	return [["Dictate or transcribe audio", open], ["Import audio for transcription…", _import.bind("audio")],
		["Desktop screenshot…", open.bind(true)], ["Import screenshot…", _import.bind("image")]]

func _import(kind: String) -> void:
	if stage.is_empty():
		open(kind == "image")
		_pick(kind)

func open(images := false) -> void:
	if not stage.is_empty():
		return
	if not is_open():
		app._close_panels()
	panel.show()
	_tab(images)

func _colors() -> void:
	if not is_open():
		return
	var frame: StyleBoxFlat = app._style(app.surface, 14)
	frame.set_content_margin_all(14)
	frame.set_border_width_all(1)
	frame.border_color = app.border
	frame.shadow_size = 10
	frame.shadow_color = Color(0, 0, 0, 0.16)
	panel.add_theme_stylebox_override("panel", frame)
	_info(status.text, status_error)
	for i in tabs.size():
		var active := i == int(screen.visible)
		tabs[i].add_theme_color_override("font_color", app.MINT if active else app.fg)
		tabs[i].add_theme_stylebox_override("normal", app._style(app.surface.lerp(app.MINT, 0.13) if active else app.surface))

func _tab(images: bool) -> void:
	screen.visible = images
	voice.visible = not images
	_colors()
	if images:
		capture_tool = "" if DisplayServer.has_feature(DisplayServer.FEATURE_SCREEN_CAPTURE) else _tool("grim")
		capture_button.text = "Capture all displays" if capture_tool else "Capture this display"
		_info("Review your screenshot." if preview.texture else "No image selected.")
	else:
		_info("Requires ffmpeg and whisper-cli on PATH. Ask drafts stay unsent.")

func is_open() -> bool:
	return panel.visible

func close() -> void:
	picker.hide()
	_cancel()
	_discard()
	panel.hide()

func changed(op: String) -> void:
	if op in ["new", "open", "demo"]:
		close()
		transcript.clear()

func _exit_tree() -> void:
	_cleanup()

func handle_key(event: InputEventKey) -> bool:
	if is_open() and event.pressed and not event.echo and event.keycode == KEY_ESCAPE:
		if stage:
			_cancel()
		else:
			close()
		return true
	return false

func _info(message: String, error := false) -> void:
	status_error = error
	status.text = message
	status.add_theme_color_override("font_color", (Color("#ff9990") if app.dark else Color("#ad362e")) if error else app.MUTED)

func _pick(kind: String) -> void:
	if not is_open() or stage:
		return
	if kind == "audio" and (not model or not FileAccess.file_exists(model)):
		kind = "model_then_audio"
	picking = kind
	match kind:
		"image":
			picker.title = "Choose screenshot"
			picker.filters = ["*.png,*.jpg,*.jpeg,*.webp ; Images"]
		"model", "model_then_audio":
			picker.title = "Choose local whisper.cpp model" + (" before audio" if kind == "model_then_audio" else "")
			picker.filters = ["*.bin ; GGML model"]
		"audio":
			picker.title = "Choose audio to transcribe locally"
			picker.filters = ["*.wav,*.mp3,*.flac,*.m4a,*.aac,*.ogg,*.opus,*.webm ; Audio"]
	picker.current_file = ""
	picker.popup_centered_ratio(0.72)

func _picked(path: String) -> void:
	if not is_open() or stage:
		return
	match picking:
		"model", "model_then_audio":
			_set_model(path)
			_info("Ready to record or import audio.")
			if picking == "model_then_audio":
				_pick.call_deferred("audio")
		"audio":
			_audio(path)
		"image":
			var file := FileAccess.open(path, FileAccess.READ)
			if file == null or file.get_length() > 20 * 1024 * 1024:
				_info("Choose a readable image up to 20 MiB.", true)
				return
			_review(Image.load_from_file(path))

func _set_model(path: String) -> void:
	model = path
	model_button.text = path.get_file()
	model_button.tooltip_text = path

func _note(title: String, body: String) -> bool:
	var pos: Vector2 = app.canvas.center_world() - app.canvas.CARD * 0.5
	return app._apply({"op":"add", "title":title, "body":body, "x":pos.x, "y":pos.y})

func _send_note() -> void:
	var text := transcript.text.strip_edges()
	if text.is_empty():
		_info("Write or transcribe something first.", true)
	elif _note("Transcript", text):
		transcript.clear()
		close()
		app._choose("select")

func _send_draft() -> void:
	var text := transcript.text.strip_edges()
	if text.is_empty():
		_info("Write or transcribe something first.", true)
		return
	var draft: TextEdit = app.chat_panel.draft
	if not draft.editable:
		_info("Wait for Ask to finish before adding to the draft.", true)
		return
	_append(draft, text)
	transcript.clear()
	close()
	app.chat()

func _append(field: TextEdit, text: String) -> void:
	field.remove_secondary_carets()
	field.deselect()
	var last := field.get_line_count() - 1
	field.set_caret_line(last)
	field.set_caret_column(field.get_line(last).length())
	field.insert_text_at_caret(("" if field.text.is_empty() else "\n") + text)

func _capture() -> void:
	if not capture_tool and not DisplayServer.has_feature(DisplayServer.FEATURE_SCREEN_CAPTURE):
		_info("Desktop capture unavailable here. Import a screenshot from your system tool.", true)
		return
	_busy("capture")
	_info("Capturing display in 3 seconds…")

func _review(image: Image) -> void:
	if image == null or image.is_empty():
		_info("Could not read the image. Check screen permissions or import a PNG.", true)
		return
	if image.get_width() * image.get_height() > 40000000:
		_info("Choose an image up to 40 megapixels.", true)
		return
	preview.texture = ImageTexture.create_from_image(image)
	_info("%d × %d px  ·  Choose where to attach this image." % [image.get_width(), image.get_height()])

func _discard() -> void:
	preview.texture = null
	_info("No image selected.")

func _attach(create: bool) -> void:
	if not preview.texture:
		_info("Capture or import a screenshot first.", true)
		return
	if not create and not app.canvas.selected_id():
		_info("Select a card on the canvas first.", true)
		return
	var folder := _private_folder()
	if folder == null:
		_info("Cannot create temporary folder.", true)
		return
	var path := folder.get_current_dir().path_join("Screenshot.png")
	var data := preview.texture.get_image().save_png_to_buffer()
	if data.size() > 20 * 1024 * 1024 or data.is_empty():
		_info("Use a smaller screenshot. The PNG limit is 20 MiB.", true)
		return
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null or not file.store_buffer(data):
		_info("Cannot write screenshot.", true)
		return
	file.close()
	if create and not _note("Screenshot", ""):
		return
	if app._apply({"op":"attach", "id":app.canvas.selected_id(), "path":path}):
		close()
		app._choose("select")
	elif create:
		app._apply({"op":"undo"})

func _private_folder() -> DirAccess:
	# The last DirAccess reference removes this folder and its contents.
	var folder := DirAccess.create_temp("looseleaf-media")
	if folder and OS.get_name() != "Windows":
		var owner_only := FileAccess.UNIX_READ_OWNER | FileAccess.UNIX_WRITE_OWNER | FileAccess.UNIX_EXECUTE_OWNER
		if FileAccess.set_unix_permissions(folder.get_current_dir(), owner_only) != OK:
			return null
	return folder

func _tool(name: String) -> String:
	if name == "whisper-cli":
		for key in ["LOOSELEAF_WHISPER_CLI", "LOOSELEAF_WHISPER_CLI_BUILD"]:
			var path := OS.get_environment(key)
			if path.is_absolute_path() and FileAccess.file_exists(path):
				return path
	var windows := OS.get_name() == "Windows"
	for folder in OS.get_environment("PATH").split(";" if windows else ":", false):
		if folder.is_absolute_path():
			var path := folder.path_join(name + (".exe" if windows else ""))
			if FileAccess.file_exists(path):
				return path
	return ""

func _record() -> void:
	if stage == "record":
		process_info.stdio.store_string("q\n")
		_busy("stop")
		_info("Finishing recording…")
		return
	match OS.get_name():
		"Linux", "FreeBSD":
			_audio("", ["-f", "pulse", "-i", "default"])
		"macOS":
			_audio("", ["-f", "avfoundation", "-i", ":default"])
		"Windows":
			var device := windows_device.text.strip_edges()
			if device.is_empty():
				_info("Enter your microphone’s DirectShow device name first.", true)
				return
			_audio("", ["-f", "dshow", "-i", "audio=" + device])
		_:
			_info("Mic recording unavailable here. Import an audio file instead.", true)

func _audio(path: String, source := []) -> void:
	if not model or not FileAccess.file_exists(model):
		_info("Choose an existing whisper.cpp model (.bin) first.", true)
		return
	if not _tool("ffmpeg") or not _tool("whisper-cli"):
		_info("Install ffmpeg and whisper.cpp’s whisper-cli on PATH to transcribe.", true)
		return
	if path:
		var format: String = FORMATS.get(path.get_extension().to_lower(), "")
		if not format or not FileAccess.file_exists(path):
			_info("Choose a supported local audio file.", true)
			return
		source = ["-nostdin", "-protocol_whitelist", "file", "-f", format, "-i", path]
	scratch = _private_folder()
	if scratch == null:
		_info("Cannot create temporary audio folder.", true)
		return
	var args := ["-hide_banner", "-loglevel", "error", "-nostats"] + source
	if not path:
		args += ["-t", str(LIMIT)]
	args += ["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", _temp("clip.wav")]
	_info("Preparing audio locally…" if path else "Opening microphone…")
	_launch("ffmpeg", args, "convert" if path else "record")

func _temp(name: String) -> String:
	return scratch.get_current_dir().path_join(name)

func _launch(tool: String, args: Array, next: String) -> void:
	process_info = OS.execute_with_pipe(_tool(tool), args, false)
	if process_info.is_empty():
		_finish("Could not start %s." % tool, true)
		return
	_busy(next)

func _busy(next: String) -> void:
	stage = next
	started = Time.get_ticks_msec()
	for button in idle_controls + tabs:
		button.disabled = stage != ""
	if windows_device:
		windows_device.editable = stage == ""
	mic.disabled = stage != "" and stage != "record"
	mic.text = "Stop & transcribe" if stage == "record" else "Record mic"
	cancel.visible = stage != ""
	set_process(stage != "")

func _cleanup() -> void:
	if process_info:
		if OS.is_process_running(process_info.pid):
			OS.kill(process_info.pid)
		process_info = {}
	scratch = null

func _finish(message: String, error := false) -> void:
	_cleanup()
	_busy("")
	_info(message, error)

func _cancel() -> void:
	_finish("Cancelled.")

func _process(_delta: float) -> void:
	var elapsed := (Time.get_ticks_msec() - started) / 1000.0
	if stage == "capture":
		if elapsed < 3:
			_info("Capturing display in %d…" % (3 - int(elapsed)))
		elif capture_tool:
			scratch = _private_folder()
			if not scratch:
				_finish("Cannot create temporary folder.", true)
				return
			_info("Capturing all displays…")
			_launch("grim", [_temp("screen.png")], "grim")
		else:
			_busy("")
			_review(DisplayServer.screen_get_image(get_window().current_screen))
		return
	if not process_info:
		return
	# Nonblocking drains keep verbose local tools from filling their pipes.
	for pipe in [process_info.stdio, process_info.stderr]:
		pipe.get_buffer(65536)
	if stage == "transcribe" and FileAccess.file_exists(_temp("speech.txt")):
		var output := FileAccess.open(_temp("speech.txt"), FileAccess.READ)
		if output and output.get_length() > MAX_TRANSCRIPT:
			output.close()
			_finish("Transcript exceeds 256 KiB. Use a shorter clip.", true)
			return
	if OS.is_process_running(process_info.pid):
		if elapsed >= 600:
			_finish("Local tool timed out. Try a shorter clip.", true)
		elif stage == "record":
			_info("●  Recording  ·  %d:%02d / 3:00" % [int(elapsed / 60), int(elapsed) % 60])
			if elapsed >= LIMIT:
				_record()
		elif stage == "stop" and elapsed > 5:
			_finish("Microphone did not stop normally. Recording discarded.", true)
		return
	var result := OS.get_process_exit_code(process_info.pid)
	process_info = {}
	if result != 0:
		match stage:
			"record", "stop": _finish("Check microphone permissions and FFmpeg audio input support.", true)
			"grim": _finish("Capture failed. Import a screenshot from your system tool.", true)
			"convert": _finish("FFmpeg could not decode the selected file.", true)
			_: _finish("Transcription failed. Check the whisper.cpp model and audio.", true)
		return
	if stage == "grim":
		var screenshot := Image.load_from_file(_temp("screen.png"))
		_cleanup()
		_busy("")
		_review(screenshot)
		return
	if stage != "transcribe":
		_info("Transcribing locally with whisper.cpp…")
		_launch("whisper-cli", ["-m", model, "-f", _temp("clip.wav"), "-otxt", "-of", _temp("speech"), "-np", "-nt", "-l", "auto"], "transcribe")
		return
	var path := _temp("speech.txt")
	var text := FileAccess.get_file_as_string(path).strip_edges() if FileAccess.file_exists(path) else ""
	if text.is_empty():
		_finish("No speech detected. Try another recording.", true)
	else:
		_append(transcript, text)
		_finish("Review the transcript before adding it.")
