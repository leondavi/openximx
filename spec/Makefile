# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
# Specification maintenance. Usage, from the repository root:
#   make -C spec figures   regenerate every figure from its source
#   make -C spec anchors   regenerate anchors.txt
#   make -C spec check     fail on stale anchors.txt, bad cross-references or unanchored MUSTs (CI)

figures:
	$(MAKE) -C figures

anchors:
	python3 tools/gen-anchors.py

check:
	python3 tools/gen-anchors.py --check

.PHONY: figures anchors check
