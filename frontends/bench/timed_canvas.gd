extends "res://canvas.gd"

var draw_us := -1

func _draw() -> void:
	var start := Time.get_ticks_usec()
	super._draw()
	draw_us = Time.get_ticks_usec() - start
