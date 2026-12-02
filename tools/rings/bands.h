// Three parallel, stereo resonant band-pass filters at the host audio clock.
// TPT state-variable equations follow the MIT stmlib Svf used by Rings;
// normalized band-pass keeps each resonant peak at unity, then sums at 1/3.
#ifndef GR1_BANDS_H_
#define GR1_BANDS_H_
#include <algorithm>
#include <cmath>
namespace gr1 {
class Bands {
 public:
  void Init() {
    for (auto& band : state_) for (auto& channel : band) channel = {};
    for (unsigned b = 0; b < 3; ++b) {
      g_[b] = target_g_[b] = std::tan(3.14159265358979323846f * 700.f / 44100.f);
      r_[b] = target_r_[b] = 1.f;
      level_[b] = target_level_[b] = 1.f;
      last_frequency_[b] = last_resonance_[b] = -1.f;
    }
  }
  void Configure(const float* frequency, const float* resonance, const float* level) {
    for (unsigned b = 0; b < 3; ++b) {
      if (frequency[b] != last_frequency_[b]) {
        target_g_[b] = std::tan(3.14159265358979323846f * frequency[b] / 44100.f);
        last_frequency_[b] = frequency[b];
      }
      if (resonance[b] != last_resonance_[b]) {
        target_r_[b] = 1.f / (.5f * std::pow(60.f, resonance[b]));
        last_resonance_[b] = resonance[b];
      }
      target_level_[b] = level[b];
    }
  }
  void Process(float* pair) {
    float sum[2]{};
    for (unsigned b = 0; b < 3; ++b) {
      // Five-ms coefficient/level smoothing avoids a discontinuous parameter jump.
      g_[b] += .004524f * (target_g_[b] - g_[b]);
      r_[b] += .004524f * (target_r_[b] - r_[b]);
      level_[b] += .004524f * (target_level_[b] - level_[b]);
      const float g = g_[b], r = r_[b], h = 1.f / (1.f + r * g + g * g);
      for (unsigned c = 0; c < 2; ++c) {
        auto& s = state_[b][c];
        const float hp = (pair[c] - (r + g) * s.a - s.b) * h;
        const float bp = g * hp + s.a;
        const float lp = g * bp + s.b;
        s.a = Quiet(g * hp + bp); s.b = Quiet(g * bp + lp);
        sum[c] += bp * r * level_[b] / 3.f;
      }
    }
    pair[0] = sum[0]; pair[1] = sum[1];
  }
 private:
  struct State { float a, b; } state_[3][2];
  static float Quiet(float v) { return std::abs(v) < 1e-20f ? 0.f : v; }
  float last_frequency_[3], last_resonance_[3];
  float g_[3], r_[3], level_[3], target_g_[3], target_r_[3], target_level_[3];
};
}
#endif
