//! Original NROM/CHR-RAM playground. No third-party ROM or artwork is bundled.
//! The emulated 6502 drives the real NES pulse channel and controller.
//! A fixed palette and a small input indicator keep the idle picture still.
#[cfg(test)]
pub fn rom() -> Vec<u8> {
    let mut code = Vec::<u8>::new();
    let emit = |code: &mut Vec<u8>, bytes: &[u8]| code.extend_from_slice(bytes);
    emit(&mut code, &[0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xe8]); // SEI, CLD, stack, X=0
    for address in [0x2000u16, 0x2001, 0x4010] {
        emit(&mut code, &[0x8e, address as u8, (address >> 8) as u8]);
    }
    for _ in 0..2 {
        emit(&mut code, &[0x2c, 0x02, 0x20, 0x10, 0xfb]);
    } // two vblanks
    emit(&mut code, &[0xa9, 0, 0x8d, 6, 0x20, 0x8d, 6, 0x20]);
    // CHR tiles: blank background, solid color 1 (idle), color 2 (pressed).
    for byte in [0; 16]
        .into_iter()
        .chain([0xff; 8])
        .chain([0; 16])
        .chain([0xff; 8])
    {
        emit(&mut code, &[0xa9, byte, 0x8d, 7, 0x20]);
    }
    // Clear the whole nametable and attributes, independently of power-on RAM.
    emit(
        &mut code,
        &[0xa9, 0x20, 0x8d, 6, 0x20, 0xa9, 0, 0x8d, 6, 0x20],
    );
    emit(&mut code, &[0xa0, 4, 0xa2, 0, 0xa9, 0]);
    let clear = code.len();
    emit(&mut code, &[0x8d, 7, 0x20, 0xe8, 0xd0]);
    code.push((clear as isize - code.len() as isize - 1) as i8 as u8);
    emit(&mut code, &[0x88, 0xd0]);
    code.push((clear as isize - code.len() as isize - 1) as i8 as u8);
    emit(
        &mut code,
        &[0xa9, 0x3f, 0x8d, 6, 0x20, 0xa9, 0, 0x8d, 6, 0x20],
    );
    for color in [0x0f, 0x21, 0x16, 0x30] {
        emit(&mut code, &[0xa9, color, 0x8d, 7, 0x20]);
    }
    for (address, value) in [
        (0x2005u16, 0),
        (0x2005, 0),
        (0x4017, 0x40),
        (0x4015, 1),
        (0x4000, 0xbf),
        (0x4001, 0),
        (0x4002, 0xfd),
        (0x4003, 1),
        (0x2001, 0x0a),
    ] {
        emit(
            &mut code,
            &[0xa9, value, 0x8d, address as u8, (address >> 8) as u8],
        );
    }
    let main = code.len();
    emit(&mut code, &[0x2c, 2, 0x20, 0x10, 0xfb]);
    emit(
        &mut code,
        &[
            0xa9, 1, 0x8d, 0x16, 0x40, 0xa9, 0, 0x8d, 0x16, 0x40, 0xa2, 8,
        ],
    );
    let input = code.len();
    emit(&mut code, &[0xad, 0x16, 0x40, 0x4a, 0x66, 1, 0xca, 0xd0]);
    code.push((input as isize - code.len() as isize - 1) as i8 as u8);
    emit(&mut code, &[0xa5, 1, 0x49, 0x80, 0x8d, 2, 0x40]);
    // Only the central 16x16 indicator changes on button press/release.
    // LDX #1; LDA buttons; BEQ idle; INX. No frame counter or palette writes.
    emit(&mut code, &[0xa2, 1, 0xa5, 1, 0xf0, 1, 0xe8]);
    for address in [0x21cfu16, 0x21ef] {
        emit(
            &mut code,
            &[
                0xa9,
                (address >> 8) as u8,
                0x8d,
                6,
                0x20,
                0xa9,
                address as u8,
                0x8d,
                6,
                0x20,
                0x8e,
                7,
                0x20,
                0x8e,
                7,
                0x20,
            ],
        );
    }
    emit(&mut code, &[0xa9, 0, 0x8d, 5, 0x20, 0x8d, 5, 0x20, 0x4c]);
    let address = 0x8000 + main as u16;
    emit(&mut code, &address.to_le_bytes());
    let mut rom = vec![0; 16 + 16384];
    rom[..4].copy_from_slice(b"NES\x1a");
    rom[4] = 1;
    rom[16..16 + code.len()].copy_from_slice(&code);
    for offset in [0x3ffa, 0x3ffc, 0x3ffe] {
        rom[16 + offset..16 + offset + 2].copy_from_slice(&0x8000u16.to_le_bytes());
    }
    rom
}

/// Four-channel register player. The host writes $0600..$060f between frames.
/// $0620..$062f stores applied bytes; unchanged registers are never rewritten.
pub fn sound_rom() -> Vec<u8> {
    let mut code = vec![0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xe8];
    for address in [0x2000u16, 0x2001, 0x4010] {
        code.extend([0x8e, address as u8, (address >> 8) as u8]);
    }
    for _ in 0..2 {
        code.extend([0x2c, 2, 0x20, 0x10, 0xfb]);
    }
    for (a, v) in [(0x4017u16, 0x40), (0x4015, 0x0f)] {
        code.extend([0xa9, v, 0x8d, a as u8, (a >> 8) as u8]);
    }
    let registers = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 14, 15];
    // Apply every register once. No sentinel can stand for "not applied":
    // timer-high 0xff is a legal low note and must load its length counter.
    for i in registers {
        code.extend([0xad, i, 6, 0x8d, 0x20 + i, 6, 0x8d, i, 0x40]);
    }
    let main = 0x8000 + code.len() as u16;
    code.extend([0x2c, 2, 0x20, 0x10, 0xfb]);
    for i in registers {
        // LDA params+i; CMP last+i; BEQ skip; STA last+i; STA APU+i.
        code.extend([
            0xad,
            i,
            6,
            0xcd,
            0x20 + i,
            6,
            0xf0,
            6,
            0x8d,
            0x20 + i,
            6,
            0x8d,
            i,
            0x40,
        ]);
    }
    code.extend([0x4c, main as u8, (main >> 8) as u8]);
    let mut out = vec![0; 16 + 16384];
    out[..4].copy_from_slice(b"NES\x1a");
    out[4] = 1;
    out[16..16 + code.len()].copy_from_slice(&code);
    for o in [0x3ffa, 0x3ffc, 0x3ffe] {
        out[16 + o..16 + o + 2].copy_from_slice(&0x8000u16.to_le_bytes());
    }
    out
}
