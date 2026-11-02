//! Original NROM/CHR-RAM playground. No third-party ROM or artwork is bundled.
//! The emulated 6502 drives the real NES pulse channel, controller and palette.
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
    emit(&mut code, &[0xa9, 0, 0x8d, 6, 0x20, 0x8d, 6, 0x20, 0xa2, 0]);
    let pattern = code.len();
    emit(&mut code, &[0xa9, 0xaa, 0x8d, 7, 0x20, 0xe8, 0xe0, 8, 0xd0]);
    code.push((pattern as isize - code.len() as isize - 1) as i8 as u8);
    emit(&mut code, &[0xa2, 0, 0xa9, 0]);
    let plane = code.len();
    emit(&mut code, &[0x8d, 7, 0x20, 0xe8, 0xe0, 8, 0xd0]);
    code.push((plane as isize - code.len() as isize - 1) as i8 as u8);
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
    emit(&mut code, &[0x2c, 2, 0x20, 0x10, 0xfb, 0xe6, 0]);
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
    emit(
        &mut code,
        &[
            0xa9, 0x3f, 0x8d, 6, 0x20, 0xa9, 1, 0x8d, 6, 0x20, 0xa5, 0, 0x45, 1, 0x29, 0x3f, 0x8d,
            7, 0x20,
        ],
    );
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
