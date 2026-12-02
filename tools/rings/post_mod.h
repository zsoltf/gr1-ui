// Continuous post-FX destination units mirror post_fx::MOD_INDICES. Base
// settings remain immutable; only the sole audio consumer resolves CV.
#ifndef GR1_POST_MOD_H_
#define GR1_POST_MOD_H_
#include "post_fx.h"
namespace gr1 {
constexpr unsigned kPostTargets = 33;
inline float PostControl(const PostSettings& s, unsigned n) {
  if (n >= 29 && n < 33) return (n == 32 ? s.numberz_mix : s.numberz_pots[n - 29]) * 100.f;
  if (n < 8) {
    const unsigned c = n / 4;
    return (n % 4 == 0 ? s.shape[c] : n % 4 == 1 ? s.amount[c] :
            n % 4 == 2 ? s.curve[c] : s.level[c]) * 100.f;
  }
  if (n >= 17 && n < 26) {
    const unsigned b = (n - 17) / 3;
    return (n - 17) % 3 == 0 ? 100.f * std::log(s.frequency[b] / 40.f) / std::log(300.f) :
        ((n - 17) % 3 == 1 ? s.resonance[b] : s.band_level[b]) * 100.f;
  }
  switch (n) {
    case 8: return s.drive * 100.f;
    case 9: return s.noise * 100.f;
    case 10: return s.drive_mix * 100.f;
    case 11: return s.delay_ms;
    case 12: return s.feedback * 100.f;
    case 13: return s.delay_mix * 100.f;
    case 14: return s.reverb_time * 100.f;
    case 15: return s.damping * 100.f;
    case 16: return s.reverb_mix * 100.f;
    case 26: return s.band_mix * 100.f;
    case 27: return 100.f * std::log(s.noise_hz / 40.f) / std::log(300.f);
    case 28: return 20.f * std::log10(s.excite_gain);
  }
  return 0.f;
}
inline float PostMaximum(unsigned n) {
  return n == 3 || n == 7 ? 200.f : n == 11 ? 2000.f : n == 12 ? 95.f :
      n == 14 ? 98.f : n == 28 ? 36.f : 100.f;
}
inline void SetPostControl(PostSettings& s, unsigned n, float v) {
  if (n >= 29 && n < 33) {
    if (n == 32) s.numberz_mix = v * .01f;
    else s.numberz_pots[n - 29] = v * .01f;
    return;
  }
  if (n < 8) {
    const unsigned c = n / 4;
    if (n % 4 == 0) s.shape[c] = v * .01f;
    else if (n % 4 == 1) s.amount[c] = v * .01f;
    else if (n % 4 == 2) s.curve[c] = v * .01f;
    else s.level[c] = v * .01f;
  } else if (n >= 17 && n < 26) {
    const unsigned b = (n - 17) / 3;
    if ((n - 17) % 3 == 0) s.frequency[b] = 40.f * std::pow(300.f, v * .01f);
    else if ((n - 17) % 3 == 1) s.resonance[b] = v * .01f;
    else s.band_level[b] = v * .01f;
  } else switch (n) {
    case 8: s.drive = v * .01f; break;
    case 9: s.noise = v * .01f; break;
    case 10: s.drive_mix = v * .01f; break;
    case 11: s.delay_ms = v; break;
    case 12: s.feedback = v * .01f; break;
    case 13: s.delay_mix = v * .01f; break;
    case 14: s.reverb_time = v * .01f; break;
    case 15: s.damping = v * .01f; break;
    case 16: s.reverb_mix = v * .01f; break;
    case 26: s.band_mix = v * .01f; break;
    case 27: s.noise_hz = 40.f * std::pow(300.f, v * .01f); break;
    case 28: s.excite_gain = std::pow(10.f, v / 20.f); break;
  }
}
}  // namespace gr1
#endif
