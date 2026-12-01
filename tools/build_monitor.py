#!/usr/bin/env python3
"""Tiny two-pass 6502 assembler + font builder for the Phext, Inc. ROM
(the Ultima Bux clean-room monitor).

Written from scratch for this project; no external assembler.
Usage: build_monitor.py monitor.asm assets/monitor.bin

The assembler supports: labels, equates (NAME = expr), .org, .byte,
.word, .text, .fill, and the opcode subset the monitor uses.
Zero-page vs absolute selection: numeric literals written with two
hex digits ($XX) and equates valued < $100 are zero-page; labels and
wider literals are absolute.

Self-check: before assembling the monitor, the assembler assembles
the known SUM_PROG listing and compares against the reference bytes
shipped in bux's cpu6502.rs. A mismatch aborts the build.

Copyright (c) 2026 Phext, Inc. MIT license.
"""

import re
import sys

# ---------------------------------------------------------------- font
# Hand-drawn 6x7 glyphs in 8-row cells (row 7 blank). '#' = lit pixel.
# Charset $20-$5F; the monitor folds lowercase to uppercase.
FONT_ART = {
    ' ':  ["......", "......", "......", "......", "......", "......", "......"],
    '!':  ["..#...", "..#...", "..#...", "..#...", "..#...", "......", "..#..."],
    '"':  [".#.#..", ".#.#..", ".#.#..", "......", "......", "......", "......"],
    '#':  [".#.#..", ".#.#..", "######", ".#.#..", ".#.#..", "######", ".#.#.."],
    '$':  ["..#...", ".#####", "#.#.#.", ".####.", ".#.#.#", "#####.", "..#..."],
    '%':  ["##...#", "##..#.", "....#.", "...#..", "..#...", ".#..##", ".#...#"],
    '&':  [".##...", "#..#..", "#.#...", ".#....", "#.#.#.", "#..#..", ".##.#."],
    "'":  ["..#...", "..#...", ".#....", "......", "......", "......", "......"],
    '(':  ["....#.", "...#..", "..#...", "..#...", "..#...", "...#..", "....#."],
    ')':  [".#....", "..#...", "...#..", "...#..", "...#..", "..#...", ".#...."],
    '*':  ["......", "#.#.#.", ".###..", "#####.", ".###..", "#.#.#.", "......"],
    '+':  ["......", "..#...", "..#...", "######", "..#...", "..#...", "......"],
    ',':  ["......", "......", "......", "......", "..#...", "..#...", ".#...."],
    '-':  ["......", "......", "......", "######", "......", "......", "......"],
    '.':  ["......", "......", "......", "......", "......", "......", "..#..."],
    '/':  [".....#", "....#.", "....#.", "...#..", "..#...", "..#...", ".#...."],
    '0':  [".####.", "#....#", "#....#", "#....#", "#....#", "#....#", ".####."],
    '1':  ["..#...", ".##...", "..#...", "..#...", "..#...", "..#...", ".###.."],
    '2':  [".####.", "#....#", ".....#", "....#.", "...#..", "..#...", "######"],
    '3':  [".####.", "#....#", ".....#", "..###.", ".....#", "#....#", ".####."],
    '4':  ["....#.", "...##.", "..#.#.", ".#..#.", "######", "....#.", "....#."],
    '5':  ["######", "#.....", "#####.", ".....#", ".....#", "#....#", ".####."],
    '6':  [".####.", "#.....", "#.....", "#####.", "#....#", "#....#", ".####."],
    '7':  ["######", ".....#", "....#.", "....#.", "...#..", "...#..", "...#.."],
    '8':  [".####.", "#....#", "#....#", ".####.", "#....#", "#....#", ".####."],
    '9':  [".####.", "#....#", "#....#", ".#####", ".....#", ".....#", ".####."],
    ':':  ["......", "..#...", "..#...", "......", "......", "..#...", "..#..."],
    ';':  ["......", "..#...", "..#...", "......", "......", "..#...", ".#...."],
    '<':  ["....#.", "...#..", "..#...", ".#....", "..#...", "...#..", "....#."],
    '=':  ["......", "......", "######", "......", "######", "......", "......"],
    '>':  [".#....", "..#...", "...#..", "....#.", "...#..", "..#...", ".#...."],
    '?':  [".####.", "#....#", ".....#", "....#.", "...#..", "......", "...#.."],
    '@':  [".####.", "#....#", "#.###.", "#.#.#.", "#.#...", "#....#", ".####."],
    'A':  [".####.", "#....#", "#....#", "######", "#....#", "#....#", "#....#"],
    'B':  ["#####.", "#....#", "#....#", "#####.", "#....#", "#....#", "#####."],
    'C':  [".####.", "#.....", "#.....", "#.....", "#.....", "#.....", ".####."],
    'D':  ["####..", "#...#.", "#...#.", "#...#.", "#...#.", "#...#.", "####.."],
    'E':  ["######", "#.....", "#.....", "#####.", "#.....", "#.....", "######"],
    'F':  ["######", "#.....", "#.....", "#####.", "#.....", "#.....", "#....."],
    'G':  [".####.", "#.....", "#.....", "#.###.", "#...#.", "#...#.", ".###.."],
    'H':  ["#....#", "#....#", "#....#", "######", "#....#", "#....#", "#....#"],
    'I':  [".###..", "..#...", "..#...", "..#...", "..#...", "..#...", ".###.."],
    'J':  ["...###", ".....#", ".....#", ".....#", ".....#", "#....#", ".#..#."],
    'K':  ["#....#", "#...#.", "#..#..", "###...", "#..#..", "#...#.", "#....#"],
    'L':  ["#.....", "#.....", "#.....", "#.....", "#.....", "#.....", "######"],
    'M':  ["#....#", "##..##", "#.#.#.", "#.#.#.", "#....#", "#....#", "#....#"],
    'N':  ["#....#", "#....#", "##...#", "#.#..#", "#..#.#", "#...##", "#....#"],
    'O':  [".####.", "#....#", "#....#", "#....#", "#....#", "#....#", ".####."],
    'P':  ["#####.", "#....#", "#....#", "#####.", "#.....", "#.....", "#....."],
    'Q':  [".####.", "#....#", "#....#", "#....#", "#.#..#", "#..#..", ".##.#."],
    'R':  ["#####.", "#....#", "#....#", "#####.", "#.#...", "#..#..", "#...#."],
    'S':  [".#####", "#.....", "#.....", ".####.", ".....#", ".....#", "#####."],
    'T':  ["######", "..#...", "..#...", "..#...", "..#...", "..#...", "..#..."],
    'U':  ["#....#", "#....#", "#....#", "#....#", "#....#", "#....#", ".####."],
    'V':  ["#....#", "#....#", "#....#", "#....#", "#....#", ".#..#.", "..##.."],
    'W':  ["#....#", "#....#", "#....#", "#.#.#.", "#.#.#.", "##..##", "#....#"],
    'X':  ["#....#", ".#..#.", "..##..", "..##..", ".#..#.", ".#..#.", "#....#"],
    'Y':  ["#....#", ".#..#.", ".#..#.", "..##..", "..#...", "..#...", "..#..."],
    'Z':  ["######", ".....#", "....#.", "...#..", "..#...", ".#....", "######"],
    '[':  ["..####", "..#...", "..#...", "..#...", "..#...", "..#...", "..####"],
    '\\': [".#....", "..#...", "..#...", "...#..", "....#.", "....#.", ".....#"],
    ']':  ["####..", "...#..", "...#..", "...#..", "...#..", "...#..", "####.."],
    '^':  ["..#...", ".#.#..", "......", "......", "......", "......", "......"],
    '_':  ["......", "......", "......", "......", "......", "......", "######"],
}


def font_bytes():
    out = bytearray()
    for code in range(0x20, 0x60):
        art = FONT_ART[chr(code)]
        assert len(art) == 7
        for row in art:
            assert len(row) == 6, (chr(code), row)
            b = 0
            for c, px in enumerate(row):
                if px == '#':
                    b |= 1 << (7 - c)
            out.append(b)
        out.append(0)  # blank 8th row
    return bytes(out)


# ---------------------------------------------------------------- opcodes
# mode keys: imp acc imm zp zpx zpy abs absx absy indx indy ind rel
OPCODES = {
    'LDA': {'imm': 0xA9, 'zp': 0xA5, 'zpx': 0xB5, 'abs': 0xAD, 'absx': 0xBD, 'absy': 0xB9, 'indx': 0xA1, 'indy': 0xB1},
    'LDX': {'imm': 0xA2, 'zp': 0xA6, 'zpy': 0xB6, 'abs': 0xAE, 'absy': 0xBE},
    'LDY': {'imm': 0xA0, 'zp': 0xA4, 'zpx': 0xB4, 'abs': 0xAC, 'absx': 0xBC},
    'STA': {'zp': 0x85, 'zpx': 0x95, 'abs': 0x8D, 'absx': 0x9D, 'absy': 0x99, 'indx': 0x81, 'indy': 0x91},
    'STX': {'zp': 0x86, 'zpy': 0x96, 'abs': 0x8E},
    'STY': {'zp': 0x84, 'zpx': 0x94, 'abs': 0x8C},
    'ADC': {'imm': 0x69, 'zp': 0x65, 'abs': 0x6D, 'indy': 0x71},
    'SBC': {'imm': 0xE9, 'zp': 0xE5, 'abs': 0xED},
    'AND': {'imm': 0x29, 'zp': 0x25, 'abs': 0x2D},
    'ORA': {'imm': 0x09, 'zp': 0x05, 'abs': 0x0D},
    'EOR': {'imm': 0x49, 'zp': 0x45, 'abs': 0x4D},
    'CMP': {'imm': 0xC9, 'zp': 0xC5, 'abs': 0xCD},
    'CPX': {'imm': 0xE0, 'zp': 0xE4, 'abs': 0xEC},
    'CPY': {'imm': 0xC0, 'zp': 0xC4, 'abs': 0xCC},
    'INC': {'zp': 0xE6, 'abs': 0xEE},
    'DEC': {'zp': 0xC6, 'abs': 0xCE},
    'ASL': {'acc': 0x0A, 'zp': 0x06, 'abs': 0x0E},
    'LSR': {'acc': 0x4A, 'zp': 0x46, 'abs': 0x4E},
    'ROL': {'acc': 0x2A, 'zp': 0x26, 'abs': 0x2E},
    'ROR': {'acc': 0x6A, 'zp': 0x66, 'abs': 0x6E},
    'BIT': {'zp': 0x24, 'abs': 0x2C},
    'JMP': {'abs': 0x4C, 'ind': 0x6C},
    'JSR': {'abs': 0x20},
    'BPL': {'rel': 0x10}, 'BMI': {'rel': 0x30}, 'BVC': {'rel': 0x50},
    'BVS': {'rel': 0x70}, 'BCC': {'rel': 0x90}, 'BCS': {'rel': 0xB0},
    'BNE': {'rel': 0xD0}, 'BEQ': {'rel': 0xF0},
    'TAX': {'imp': 0xAA}, 'TAY': {'imp': 0xA8}, 'TXA': {'imp': 0x8A},
    'TYA': {'imp': 0x98}, 'TSX': {'imp': 0xBA}, 'TXS': {'imp': 0x9A},
    'PHA': {'imp': 0x48}, 'PHP': {'imp': 0x08}, 'PLA': {'imp': 0x68},
    'PLP': {'imp': 0x28}, 'INX': {'imp': 0xE8}, 'INY': {'imp': 0xC8},
    'DEX': {'imp': 0xCA}, 'DEY': {'imp': 0x88},
    'CLC': {'imp': 0x18}, 'SEC': {'imp': 0x38}, 'CLI': {'imp': 0x58},
    'SEI': {'imp': 0x78}, 'CLV': {'imp': 0xB8}, 'CLD': {'imp': 0xD8},
    'SED': {'imp': 0xF8}, 'NOP': {'imp': 0xEA},
    'RTS': {'imp': 0x60}, 'RTI': {'imp': 0x40}, 'BRK': {'imp': 0x00},
}
MODE_SIZE = {'imp': 1, 'acc': 1, 'imm': 2, 'zp': 2, 'zpx': 2, 'zpy': 2,
             'indx': 2, 'indy': 2, 'rel': 2, 'abs': 3, 'absx': 3, 'absy': 3, 'ind': 3}


class AsmError(Exception):
    pass


def parse_expr(tok, symbols):
    """Evaluate a numeric literal / symbol / <sym / >sym. Returns (value, is_short_literal)."""
    tok = tok.strip()
    if tok.startswith('<'):
        return parse_expr(tok[1:], symbols)[0] & 0xFF, True
    if tok.startswith('>'):
        return (parse_expr(tok[1:], symbols)[0] >> 8) & 0xFF, True
    if tok.startswith('$'):
        return int(tok[1:], 16), len(tok) == 3
    if tok.startswith('%'):
        return int(tok[1:], 2), True
    if tok.startswith("'") and tok.endswith("'") and len(tok) == 3:
        return ord(tok[1]), True
    if '+' in tok:
        total, short = 0, True
        for part in tok.split('+'):
            v, s = parse_expr(part, symbols)
            total += v
            short = short and s
        return total, short
    if tok.isdigit():
        return int(tok), int(tok) < 256
    if tok in symbols:
        return symbols[tok], False
    raise AsmError(f"unknown symbol: {tok}")


def split_operands(s):
    """Split a comma list at top level (not inside quotes/parens)."""
    parts, depth, cur, inq = [], 0, '', False
    for ch in s:
        if inq:
            cur += ch
            if ch == '"':
                inq = False
            continue
        if ch == '"':
            inq = True
            cur += ch
        elif ch == '(':
            depth += 1
            cur += ch
        elif ch == ')':
            depth -= 1
            cur += ch
        elif ch == ',' and depth == 0:
            parts.append(cur.strip())
            cur = ''
        else:
            cur += ch
    if cur.strip():
        parts.append(cur.strip())
    return parts


def decode_text(s):
    """Decode a quoted .text body with \\r \\n \\\\ \\" escapes."""
    assert s.startswith('"') and s.endswith('"')
    body = s[1:-1]
    out = bytearray()
    i = 0
    while i < len(body):
        ch = body[i]
        if ch == '\\' and i + 1 < len(body):
            nxt = body[i + 1]
            out.append({'r': 13, 'n': 13, '\\': 92, '"': 34, '0': 0}[nxt])
            i += 2
        else:
            out.append(ord(ch))
            i += 1
    return bytes(out)


def try_parse(tok, symbols):
    """parse_expr that tolerates forward references (pass 1): an
    unknown identifier is treated as a 16-bit absolute value."""
    try:
        return parse_expr(tok, symbols)
    except AsmError:
        return 0x1000, False


def classify(mnemonic, operand, symbols, equ_values):
    """Return (mode, expr_token or None)."""
    if mnemonic in ('BPL', 'BMI', 'BVC', 'BVS', 'BCC', 'BCS', 'BNE', 'BEQ'):
        return 'rel', operand
    if operand == '':
        return 'imp', None
    if operand == 'A' and 'acc' in OPCODES[mnemonic]:
        return 'acc', None
    if operand.startswith('#'):
        return 'imm', operand[1:]
    m = re.fullmatch(r'\((.+)\),Y', operand)
    if m:
        return 'indy', m.group(1)
    m = re.fullmatch(r'\((.+),X\)', operand)
    if m:
        return 'indx', m.group(1)
    m = re.fullmatch(r'\((.+)\)', operand)
    if m:
        return 'ind', m.group(1)
    m = re.fullmatch(r'(.+),X', operand)
    if m:
        expr = m.group(1)
        val, short = try_parse(expr, symbols)
        if (short or val < 0x100) and 'zpx' in OPCODES[mnemonic]:
            return 'zpx', expr
        return 'absx', expr
    m = re.fullmatch(r'(.+),Y', operand)
    if m:
        expr = m.group(1)
        val, short = try_parse(expr, symbols)
        if (short or val < 0x100) and 'zpy' in OPCODES[mnemonic]:
            return 'zpy', expr
        return 'absy', expr
    val, short = try_parse(operand, symbols)
    is_equ_zp = operand in equ_values and equ_values[operand] < 0x100
    if (short or is_equ_zp or (val < 0x100 and operand not in symbols)) and 'zp' in OPCODES[mnemonic]:
        return 'zp', operand
    return 'abs', operand


def assemble(source):
    """Two-pass assembly. Returns (image_bytes, origin, symbols)."""
    lines = source.splitlines()
    symbols = {}
    equ_values = {}
    # Pass 0: equates (they may be referenced by later equates only simply)
    stmts = []  # (lineno, label, mnemonic/directive, operand)
    for lineno, raw in enumerate(lines, 1):
        line = raw.split(';', 1)[0].strip()
        if not line:
            continue
        m = re.fullmatch(r'([A-Za-z_]\w*)\s*=\s*(.+)', line)
        if m:
            val, _ = parse_expr(m.group(2), {**symbols, **equ_values})
            equ_values[m.group(1)] = val
            symbols[m.group(1)] = val
            continue
        label = None
        m = re.match(r'([A-Za-z_]\w*):\s*(.*)', line)
        if m:
            label = m.group(1)
            line = m.group(2).strip()
        if not line:
            stmts.append((lineno, label, None, ''))
            continue
        parts = line.split(None, 1)
        mnemonic = parts[0].upper()
        operand = parts[1].strip() if len(parts) > 1 else ''
        stmts.append((lineno, label, mnemonic, operand))

    def stmt_size(mnemonic, operand, syms):
        if mnemonic is None:
            return 0
        if mnemonic == '.ORG':
            return 0
        if mnemonic == '.BYTE':
            return len(split_operands(operand))
        if mnemonic == '.WORD':
            return 2 * len(split_operands(operand))
        if mnemonic == '.TEXT':
            return len(decode_text(operand))
        if mnemonic == '.FILL':
            n, _ = parse_expr(split_operands(operand)[0], syms)
            return n
        if mnemonic == '.FONT':
            return len(font_bytes())
        mode, _ = classify(mnemonic, operand, syms, equ_values)
        return MODE_SIZE[mode]

    # Pass 1: addresses
    pc = None
    origin = None
    for lineno, label, mnemonic, operand in stmts:
        if mnemonic == '.ORG':
            pc, _ = parse_expr(operand, symbols)
            if origin is None:
                origin = pc
            if label:
                symbols[label] = pc
            continue
        if pc is None:
            raise AsmError(f"line {lineno}: no .org before code")
        if label:
            symbols[label] = pc
        pc += stmt_size(mnemonic, operand, symbols)
    if origin is None:
        raise AsmError("no .org found")

    # Pass 2: emit
    out = bytearray()
    pc = origin
    for lineno, label, mnemonic, operand in stmts:
        if mnemonic is None:
            continue
        if mnemonic == '.ORG':
            target, _ = parse_expr(operand, symbols)
            if target < pc:
                raise AsmError(f"line {lineno}: .org moves backwards")
            out.extend(b'\x00' * (target - pc))
            pc = target
            continue
        if mnemonic == '.BYTE':
            for tok in split_operands(operand):
                v, _ = parse_expr(tok, symbols)
                out.append(v & 0xFF)
                pc += 1
            continue
        if mnemonic == '.WORD':
            for tok in split_operands(operand):
                v, _ = parse_expr(tok, symbols)
                out += bytes([v & 0xFF, (v >> 8) & 0xFF])
                pc += 2
            continue
        if mnemonic == '.TEXT':
            data = decode_text(operand)
            out += data
            pc += len(data)
            continue
        if mnemonic == '.FILL':
            parts = split_operands(operand)
            n, _ = parse_expr(parts[0], symbols)
            v, _ = parse_expr(parts[1], symbols) if len(parts) > 1 else (0, True)
            out += bytes([v & 0xFF]) * n
            pc += n
            continue
        if mnemonic == '.FONT':
            data = font_bytes()
            out += data
            pc += len(data)
            continue
        mode, expr = classify(mnemonic, operand, symbols, equ_values)
        try:
            opcode = OPCODES[mnemonic][mode]
        except KeyError:
            raise AsmError(f"line {lineno}: {mnemonic} has no {mode} mode")
        out.append(opcode)
        if mode in ('imm', 'zp', 'zpx', 'zpy', 'indx', 'indy'):
            v, _ = parse_expr(expr, symbols)
            out.append(v & 0xFF)
        elif mode in ('abs', 'absx', 'absy', 'ind'):
            v, _ = parse_expr(expr, symbols)
            out += bytes([v & 0xFF, (v >> 8) & 0xFF])
        elif mode == 'rel':
            v, _ = parse_expr(expr, symbols)
            off = v - (pc + 2)
            if not -128 <= off <= 127:
                raise AsmError(f"line {lineno}: branch out of range ({off})")
            out.append(off & 0xFF)
        pc += MODE_SIZE[mode]
    return bytes(out), origin, symbols


SUM_PROG_SRC = """
.org $0600
START:  LDA #$00
        STA $10
        STA $11
        LDX #$FF
LOOP:   TXA
        CLC
        ADC $10
        STA $10
        LDA #$00
        ADC $11
        STA $11
        DEX
        BNE LOOP
SELF:   JMP SELF
"""
SUM_PROG_REF = bytes([
    0xA9, 0x00, 0x85, 0x10, 0x85, 0x11, 0xA2, 0xFF, 0x8A, 0x18,
    0x65, 0x10, 0x85, 0x10, 0xA9, 0x00, 0x65, 0x11, 0x85, 0x11,
    0xCA, 0xD0, 0xF1, 0x4C, 0x17, 0x06,
])


def main():
    image, _, _ = assemble(SUM_PROG_SRC)
    if image != SUM_PROG_REF:
        print("ASSEMBLER SELF-CHECK FAILED", file=sys.stderr)
        print(" got:", image.hex(), file=sys.stderr)
        print("want:", SUM_PROG_REF.hex(), file=sys.stderr)
        return 1
    src_path, out_path = sys.argv[1], sys.argv[2]
    with open(src_path) as f:
        source = f.read()
    image, origin, symbols = assemble(source)
    with open(out_path, 'wb') as f:
        f.write(image)
    import hashlib
    print(f"assembled {src_path}: origin ${origin:04X}, {len(image)} bytes, "
          f"sha256 {hashlib.sha256(image).hexdigest()}")
    for name in ('RESET', 'FONT', 'MAIN'):
        if name in symbols:
            print(f"  {name} = ${symbols[name]:04X}")
    return 0


if __name__ == '__main__':
    sys.exit(main())
