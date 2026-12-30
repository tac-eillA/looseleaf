extends Node
## Only an explicitly reviewed in-memory snapshot may be scheduled.
const HISTORY := "user://job-history.json"
const INTERVALS := [0, 60, 900, 3600, 86400]
var app
var worker := LooseleafLocal.new()
var page: VBoxContainer
var active := ""
var document := ""
var interval := 0
var remaining := 0
var running := false
var timer := Timer.new()
var history := []
var latest := ""
var status: Label
var history_loaded := false

func setup(host) -> void:
	app = host
	add_child(timer)
	timer.one_shot = true
	timer.timeout.connect(_start)
	set_process(false)

func actions() -> Array:
	return [["Automation · Local jobs", open], ["Save canvas as local job…", _save],
		["Automation · Run history", _history], ["Automation · Stop job", stop]]

func is_open() -> bool:
	return is_instance_valid(page) and app.desk.modal.visible and app.desk.content == page

func close() -> void:
	if is_open():
		app.desk.modal.hide()

func changed(_op: String) -> void:
	pass

func handle_key(event: InputEventKey) -> bool:
	if is_open() and event.keycode == KEY_ESCAPE:
		close()
		return true
	return false

func _page(title: String) -> void:
	app.desk._page(title, Vector2i(690, 540))
	page = app.desk.content

func _save() -> void:
	app.library_panel.save_cards("", true)

func open() -> void:
	_page("Automation")
	var desk = app.desk
	var row: HBoxContainer = desk._row(page)
	desk._primary(row, "Save canvas as job…", _save)
	app._button(row, "History", "", _history)
	if latest:
		app._button(row, "Last output", "", _output)
	if active:
		app._button(row, "Stop job", "", stop)
	status = desk._label(page, _status(), app.MINT)
	desk._label(page, "Jobs use frozen copies of your cards. Review each copy to allow an offline run or a schedule while Looseleaf stays open.")
	var list: VBoxContainer = desk._list()
	var jobs: Array = app.library_panel.records(app.library_panel.JOBS)
	if jobs.is_empty():
		desk._label(list, "No saved jobs. Add a function to the canvas, then save a job.")
	for item in jobs:
		desk._item(list, item.name, item.description if item.description else "Review job and choose a trigger", _review.bind(item))

func _status() -> String:
	if running:
		return "Running  ·  " + active.left(55)
	if active:
		return "%s  ·  Next in %ds  ·  %d runs left" % [active.left(40), ceili(timer.time_left), remaining]
	return "No active permissions"

func _review(item: Dictionary) -> void:
	var reply: Dictionary = JSON.parse_string(worker.read_document(ProjectSettings.globalize_path(item.path)))
	if reply.has("error"):
		app.desk.feedback.text = reply.error
		app.desk.feedback.show()
		return
	var doc: Dictionary = JSON.parse_string(reply.document)
	_page("Review local job")
	var desk = app.desk
	desk._label(page, doc.name.left(80), app.fg, 17)
	desk._label(page, "Allows sandboxed Lua on these stored inputs only. No live feeds, agents or external file actions. Runs immediately, then repeats up to 100 total runs. Stops on error or exit.")
	desk._text(page, app.library_panel.review_text(doc), false)
	var trigger := OptionButton.new()
	for label in ["Once", "Every minute", "Every 15 minutes", "Hourly", "Daily"]:
		trigger.add_item(label)
	page.add_child(trigger)
	var row: HBoxContainer = desk._row(page)
	var allow: Button = desk._primary(row, "Allow once & run", func():
		_approve(reply.document, INTERVALS[trigger.selected]))
	trigger.item_selected.connect(func(i): allow.text = "Allow once & run" if i == 0 else "Allow & start schedule")
	allow.disabled = not active.is_empty()
	if active:
		desk._label(page, "Stop the active job before approving another.")
	app._button(row, "Back", "", open)
	app._button(row, "Delete…", "", _delete.bind(item)).disabled = not active.is_empty()

func _delete(item: Dictionary) -> void:
	_page("Delete local job?")
	app.desk._label(page, "Remove “%s” from saved jobs? Its history will remain." % item.name.left(70))
	var row: HBoxContainer = app.desk._row(page)
	app.desk._primary(row, "Delete permanently", func():
		if DirAccess.remove_absolute(item.path) == OK:
			open()
		else:
			app.desk.feedback.text = "Could not remove job."
			app.desk.feedback.show())
	app._button(row, "Cancel", "", open)

func _approve(snapshot: String, seconds: int) -> void:
	if active or seconds not in INTERVALS:
		return
	document = snapshot
	active = JSON.parse_string(snapshot).name
	interval = seconds
	remaining = 1 if seconds == 0 else 100
	latest = ""
	_start()
	open()

func _start() -> void:
	if active.is_empty() or running or remaining <= 0:
		return
	remaining -= 1
	var error: String = worker.start_offline(document)
	if error:
		_finish({"error":error})
		return
	running = true
	set_process(true)

func _process(_delta: float) -> void:
	if is_instance_valid(status) and status.is_visible_in_tree():
		status.text = _status()
	if running:
		var reply: String = worker.poll()
		if reply:
			_finish(JSON.parse_string(reply))

func _finish(report: Dictionary) -> void:
	running = false
	var error: String = report.get("error", "")
	var lines := PackedStringArray()
	if error:
		lines.append(error)
	for result in report.get("results", []):
		lines.append(result.title + "\n" + result.text)
	latest = "\n\n".join(lines)
	_record("Failed" if error else "Completed")
	if error or remaining <= 0:
		_revoke()
	else:
		timer.start(interval)
	if is_open() and is_instance_valid(status) and status.get_parent() == page:
		open()
	else:
		app._message("Local job failed · See Automation" if error else "Local job finished · See Automation", not error.is_empty())

func _revoke() -> void:
	timer.stop()
	set_process(false)
	document = ""
	active = ""
	running = false
	remaining = 0

func stop() -> void:
	if active.is_empty():
		app._message("No active job")
		return
	if running:
		worker.cancel()
	_record("Stopped")
	_revoke()
	if is_open():
		open()
	else:
		app._message("Local job stopped")

func _load_history() -> void:
	if history_loaded:
		return
	history_loaded = true
	if FileAccess.file_exists(HISTORY):
		var rows = JSON.parse_string(FileAccess.get_file_as_string(HISTORY))
		if rows is Array:
			for row in rows.slice(0, 100):
				if row is String:
					history.append(row)

func _record(state: String) -> void:
	_load_history()
	history.push_front("%s  ·  %s  ·  %s" % [Time.get_datetime_string_from_system(false, true), state, active])
	if history.size() > 100:
		history.pop_back()
	var file := FileAccess.open(HISTORY, FileAccess.WRITE)
	if file:
		file.store_string(JSON.stringify(history))
	else:
		app._message("Could not save local job history", true)

func _history() -> void:
	_load_history()
	_page("Local job history")
	app.desk._label(page, "Last 100 events  ·  Outputs are kept in memory only.", app.MINT)
	var list: VBoxContainer = app.desk._list()
	if history.is_empty():
		app.desk._label(list, "No runs yet.")
	for entry in history:
		app.desk._label(list, entry, app.fg)
	app._button(app.desk._row(page), "Back to jobs", "", open)

func _output() -> void:
	_page("Last job output")
	app.desk._text(page, latest, false)
	app._button(app.desk._row(page), "Back to jobs", "", open)
