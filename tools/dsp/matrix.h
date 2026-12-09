#ifndef GR1_DSP_MATRIX_H_
#define GR1_DSP_MATRIX_H_
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace gr1_dsp {
struct GainRamp {
  float current=0.f,target=0.f,step=0.f;
  uint32_t remaining=0;
  float Next() {if(remaining) current=--remaining?current+step:target;return current;}
};
// Prepared sparse storage is sized by the product's actual ports. Cells are
// sorted by destination then source before publication. No callback resizing.
template<class Cells> void MixPrepared(Cells& cells,const float* sources,float* destinations,size_t outputs,bool settled=false) {
  std::fill(destinations,destinations+outputs,0.f);
  if (settled) {
    for(const auto& c:cells) {const float gain=c.current;if(gain) destinations[c.destination]+=sources[c.source]*gain;}
    return;
  }
  for(auto& c:cells) {const float gain=c.Next();if(gain) destinations[c.destination]+=sources[c.source]*gain;}
}

// Audio crosspoints only. The caller owns ports, node order and feedback delay.
// All gains are explicit; no hidden normalization or clipping. Set controls
// on the audio consumer, then process one source frame at a time.
template <size_t Inputs, size_t Outputs> class Matrix {
 public:
  bool Set(size_t destination, size_t source, float gain, uint32_t samples) {
    if (destination >= Outputs || source >= Inputs || !std::isfinite(gain)) return false;
    auto& c = cells_[destination][source];
    if (c.target == gain && (samples || c.current == gain)) return true;
    c.target = gain; c.remaining = samples;
    c.step = samples ? float((double(gain) - c.current) / samples) : 0.f;
    if (!samples) c.current = gain;
    const uint64_t bit = uint64_t(1) << (source % 64);
    if (c.current || c.target) active_[destination][source / 64] |= bit;
    else { active_[destination][source / 64] &= ~bit; c.remaining = 0; }
    return true;
  }
  void Next(const float* sources, float* destinations) {
    float output[Outputs] = {};
    for (size_t d = 0; d < Outputs; ++d) {
      for (size_t word = 0; word < (Inputs + 63) / 64; ++word) {
        uint64_t live = active_[d][word];
        const size_t first = word * 64, end = std::min(Inputs, first + 64);
        const uint64_t full = end - first == 64 ? UINT64_MAX : (uint64_t(1) << (end - first)) - 1;
        const auto mix = [&](size_t s) {
          auto& c = cells_[d][s];
          c.Next();
          if (c.current) output[d] += sources[s] * c.current;
          else if (!c.remaining) active_[d][word] &= ~(uint64_t(1) << (s % 64));
        };
        if (live == full) {
          for (size_t s = first; s < end; ++s) mix(s);
        } else while (live) {
          const size_t bit = __builtin_ctzll(live);
          live &= live - 1;
          mix(first + bit);
        }
      }
    }
    // Staging preserves sources when the same frame buffer is reused.
    std::copy(output, output + Outputs, destinations);
  }
 private:
  using Cell=GainRamp;
  Cell cells_[Outputs][Inputs];
  uint64_t active_[Outputs][(Inputs + 63) / 64] = {};
};
}  // namespace gr1_dsp
#endif
