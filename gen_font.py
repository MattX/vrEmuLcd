#!/usr/bin/env python3
"""Extract font arrays from vrEmuLcd.c and emit Rust source for font.rs."""

import re
import sys

C_SRC = "../src/vrEmuLcd.c"

def parse_array(lines, start_pat, row_size):
    """Find array starting at a line matching start_pat, collect rows until '}';'"""
    in_array = False
    in_block_comment = False
    rows = []
    for line in lines:
        if not in_array:
            if re.search(start_pat, line):
                in_array = True
            continue
        # track block comments /* ... */
        if '/*' in line:
            in_block_comment = True
        if '*/' in line:
            in_block_comment = False
            continue
        if in_block_comment:
            continue
        # strip line comments
        line = re.sub(r'//.*', '', line).strip()
        if line.startswith('};'):
            break
        # find all hex values on this line
        vals = re.findall(r'0x[0-9a-fA-F]+', line)
        if vals:
            if len(vals) != row_size:
                # skip malformed lines
                continue
            rows.append(vals)
    return rows

def emit_rust_array(name, rows, row_size, elem_type="u8"):
    n = len(rows)
    print(f"pub static {name}: [[{elem_type}; {row_size}]; {n}] = [")
    for row in rows:
        vals = ', '.join(row)
        print(f"    [{vals}],")
    print("];")
    print()

with open(C_SRC) as f:
    lines = f.readlines()

print("// Auto-generated from vrEmuLcd.c — do not edit by hand.")
print()

# FONT_A00: fontA00[240][5]
rows_a00 = parse_array(lines, r'static const uint8_t fontA00', 5)
assert len(rows_a00) == 240, f"FONT_A00 has {len(rows_a00)} rows"
emit_rust_array("FONT_A00", rows_a00, 5)

# FONT_A02: fontA02[240][5]
rows_a02 = parse_array(lines, r'static const uint8_t fontA02', 5)
assert len(rows_a02) == 240, f"FONT_A02 has {len(rows_a02)} rows"
emit_rust_array("FONT_A02", rows_a02, 5)

# FONT_GFX: fontGfx[][16]  — rows may have != 16 values if commented out; skip those
rows_gfx = parse_array(lines, r'static const uint8_t fontGfx', 16)
assert len(rows_gfx) == 240, f"FONT_GFX has {len(rows_gfx)} rows"
emit_rust_array("FONT_GFX", rows_gfx, 16)
