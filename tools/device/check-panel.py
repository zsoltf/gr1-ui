#!/usr/bin/env python3
"""Verify the panel input bridge against original ELF bytes; never load the engine."""
import hashlib
import struct
from pathlib import Path
from elftools.elf.elffile import ELFFile

path = Path('device-build/package/lib/libgr.so.1.0.1')
assert hashlib.sha256(path.read_bytes()).hexdigest() == '3dbdc64487b33a28eaf55f12fe66d4184d64c85c6d88c1b18d80a93ed42bc682'
with path.open('rb') as stream:
    elf = ELFFile(stream)
    assert elf.elfclass == 32 and elf['e_machine'] == 'EM_ARM'
    symbols = {s.name: s for s in elf.get_section_by_name('.dynsym').iter_symbols()}
    expected = {'phui_actuate_pot': 0x23b88, 'phui_actuate_button': 0x289e4,
                'map_virtual_pots': 0x22e58, 'shift_enabled': 0x1b6b21,
                'phui_actuate_enc': 0x26f38, 'enc_val': 0x1b6af8}
    for name, address in expected.items():
        assert symbols[name]['st_value'] == address, name
    assert symbols['shift_enabled']['st_size'] == 1
    assert symbols['enc_val']['st_size'] == 4
    segments = list(elf.iter_segments())
    assert not any(s['p_type'] == 'PT_GNU_RELRO' for s in segments)
    rel = elf.get_section_by_name('.rel.plt')
    names = elf.get_section(rel['sh_link'])
    targets = {}
    for i, entry in enumerate(rel.iter_relocations()):
        name = names.get_symbol(entry['r_info_sym']).name
        if name in ['phui_actuate_pot', 'phui_actuate_button', 'phui_actuate_enc']:
            assert entry['r_info_type'] == 22 # R_ARM_JUMP_SLOT
            address = entry['r_offset']
            want = {'phui_actuate_pot':0x1b6480, 'phui_actuate_button':0x1b62b0,
                    'phui_actuate_enc':0x1b6874}[name]
            assert address == want and address % 4 == 0
            assert any(s['p_type'] == 'PT_LOAD' and s['p_flags'] & 2 and
                       s['p_vaddr'] <= address < s['p_vaddr'] + s['p_memsz'] for s in segments)
            targets[elf.get_section_by_name('.plt')['sh_addr'] + 20 + i * 12] = name
    assert len(targets) == 3
    text = elf.get_section_by_name('.text')
    callers = []
    data = text.data()
    for at in range(0, len(data) - 3, 4):
        word = struct.unpack_from('<I', data, at)[0]
        if word >> 24 not in [0xea, 0xeb]: continue # ARM B / BL, unconditional
        imm = word & 0xffffff
        if imm & 0x800000: imm -= 0x1000000
        address = text['sh_addr'] + at
        target = address + 8 + imm * 4
        if target in targets: callers.append((address, targets[target]))
    print('Panel dispatch call sites:', [(hex(a), n) for a, n in callers])
    assert set(callers) == {(0x20b68, 'phui_actuate_pot'),
                            (0x2184c, 'phui_actuate_pot'), (0x217f8, 'phui_actuate_button'),
                            (0x21878, 'phui_actuate_enc')}
    for address, expected in {0x26fc0:0xe35a0000, 0x26fc4:0x0a0002e9,
                              0x27b70:0xe35a0000, 0x27b74:0x0a000021,
                              0x27c00:0xe1a0500a}.items():
        assert struct.unpack_from('<I',data,address-text['sh_addr'])[0] == expected, hex(address)
    # The public actuate_pot alias is not used by this host. The host never
    # calls them; host-generated Shift/Play uses original dlsym handlers.
    mcu = symbols['handle_mcu_proto']
    assert all(mcu['st_value'] <= address < mcu['st_value'] + mcu['st_size'] for address, _ in callers if address >= 0x21000)
    # ADSR raw values are inverted before dispatch; Shift and the two volume
    # modes change virtual roles, never the four physical ADC channel IDs.
    assert struct.unpack_from('<I', data, 0x23bf0-text['sh_addr'])[0] == 0x30434004
    for address, expected in [(0x3d858, (60,59,58,61)), (0x3d868, (70,69,68,71))]:
        segment = next(s for s in segments if s['p_type'] == 'PT_LOAD' and
                       s['p_vaddr'] <= address < s['p_vaddr'] + s['p_filesz'])
        stream.seek(segment['p_offset'] + address - segment['p_vaddr'])
        assert struct.unpack('<4I', stream.read(16)) == expected
    print('Pinned panel ABI: original handlers, writable GOT slots and MCU dispatch confirmed; no engine execution.')
