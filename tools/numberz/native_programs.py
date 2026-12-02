"""Emit straight-line normal execution for the verified FV-1 catalog."""
import struct


def generate(images):
    lines = ['// Generated from the verified NumberZ program images.']
    entries = []
    for offset in range(0, len(images), 512):
        index = offset // 512
        words = struct.unpack_from('>128I', images, offset)
        lines += [f'static constexpr std::array<uint32_t, FV1_PROGRAM_WORDS> image_{index} = {{']
        for start in range(0, 128, 8):
            lines.append('    ' + ', '.join(f'0x{w:08x}u' for w in words[start:start + 8]) + ',')
        lines += ['};', f'static void run_{index}(fv1_engine& e) {{']
        end = len(words)
        while end and words[end - 1] == 17:
            end -= 1
        # The only branch is SKP. The hardware skip field counts words
        # after the current instruction, including canonical padding.
        targets = {pc: min(end, pc + 1 + ((word >> 21) & 63))
                   for pc, word in enumerate(words[:end]) if word & 31 == 17}
        labels = set(targets.values())
        for pc, word in enumerate(words[:end]):
            if pc in labels:
                lines.append(f'pc_{pc}:')
            step = f'e.native_step<image_{index}[{pc}]>()'
            if pc in targets:
                lines.append(f'    if ({step}) goto pc_{targets[pc]};')
            else:
                lines.append(f'    {step};')
        if end in labels:
            lines.append(f'pc_{end}: return;')
        lines += ['}', '']
        entries.append(f'    {{image_{index}, run_{index}}},')
    lines += ['struct NativeEntry {',
              '    const std::array<uint32_t, FV1_PROGRAM_WORDS>& words;',
              '    fv1_engine::NativeProgram run;',
              '};',
              'static constexpr NativeEntry native_catalog[] = {', *entries, '};', '',
              'static fv1_engine::NativeProgram select_native(const fv1_engine& e) {',
              '    for (const auto& entry : native_catalog) {',
              '        if (entry.words == e.words) return entry.run;',
              '    }',
              '    return nullptr;',
              '}', '']
    return '\n'.join(lines).encode()
