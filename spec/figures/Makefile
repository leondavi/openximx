# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
# Regenerates every figure of the specification from its committed text source.
# Needs Graphviz (dot) and Python 3. Usage: make -C spec/figures

DOTS := $(wildcard *.dot)
SVGS := $(DOTS:.dot=.svg)

all: f5-cfgs.dot $(SVGS) f8-litmus.svg f9-dualflow.svg

f5-cfgs.dot: f5-cfgs.py $(wildcard ../../examples/spec/10-cfg*.ximx)
	python3 f5-cfgs.py

f8-litmus.svg: f8-litmus.py
	python3 $<

f9-dualflow.svg: f9-dualflow.py
	python3 $<

%.svg: %.dot
	dot -Tsvg $< -o $@

.PHONY: all
