#!/usr/bin/env python3
"""Check original NES monitor boundary by ELF bytes; never load the engine."""
import hashlib
import struct
from pathlib import Path
from elftools.elf.elffile import ELFFile

path = Path('device-build/package/lib/libgr.so.1.0.1')
assert hashlib.sha256(path.read_bytes()).hexdigest() == '3dbdc64487b33a28eaf55f12fe66d4184d64c85c6d88c1b18d80a93ed42bc682'
with path.open('rb') as stream:
    elf = ELFFile(stream)
    symbols = {s.name: s for s in elf.get_section_by_name('.dynsym').iter_symbols()}
    symbol = symbols['synth_to_splword']
    assert symbol['st_value'] == 0x1f11c and symbol['st_size'] == 264
    text = elf.get_section_by_name('.text')
    code = text.data()
    def word(address):
        return struct.unpack_from('<I', code, address - text['sh_addr'])[0]
    # Decoded register contract, native setup and stereo strides. Numeric ALSA
    # format10 is S32_LE, access3 is RW_INTERLEAVED; rate is checked against44100.
    instructions = {0x17164:0xe30a0c44, 0x171e8:0xe3a02003,
                    0x17224:0xe3a0200a, 0x172a0:0xe30a0c44, 0x172c4:0xe3a02002,
                    0x17dac:0xe1a00008, 0x17db0:0xe59d1088, 0x17db4:0xe1a02004,
                    0x1f12c:0xe1a04000, 0x1f140:0xe2817004, 0x1f144:0xe2825004,
                    0x1f1f0:0xe2877008, 0x1f1f4:0xe2855008, 0x1f1f8:0xe2544001}
    for address, expected in instructions.items():
        assert word(address) == expected, hex(address)
    rel = elf.get_section_by_name('.rel.plt')
    names = elf.get_section(rel['sh_link'])
    entries = [(i,r) for i,r in enumerate(rel.iter_relocations())
               if names.get_symbol(r['r_info_sym']).name == 'synth_to_splword']
    assert len(entries) == 1
    index, relocation = entries[0]
    assert relocation['r_offset'] == 0x1b6214 and relocation['r_info_type'] == 22
    segments = list(elf.iter_segments())
    assert not any(s['p_type'] == 'PT_GNU_RELRO' for s in segments)
    assert any(s['p_type'] == 'PT_LOAD' and s['p_flags'] & 2 and
               s['p_vaddr'] <= 0x1b6214 < s['p_vaddr']+s['p_memsz'] for s in segments)
    target = elf.get_section_by_name('.plt')['sh_addr'] + 20 + 12 * index
    callers = []
    for offset in range(0,len(code)-3,4):
        instruction = struct.unpack_from('<I',code,offset)[0]
        if instruction >> 24 not in [0xea,0xeb]: continue
        immediate = instruction & 0xffffff
        if immediate & 0x800000: immediate -= 0x1000000
        address = text['sh_addr'] + offset
        if address + 8 + 4 * immediate == target: callers.append(address)
    assert callers == [0x17db8], callers
print('NES monitor ABI: pinned converter, sole caller, writable GOT, 44100 Hz S32 stereo confirmed; no engine execution.')
