#ifndef GR1_DSP_CONVERTER_H_
#define GR1_DSP_CONVERTER_H_
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <mutex>
#if defined(__ARM_NEON) && !defined(GR1_CONVERTER_SCALAR)
#include <arm_neon.h>
#endif
namespace gr1_dsp {
constexpr double kPi = 3.14159265358979323846;
template <int MaxPhases> struct Coefficients {
  int first_offset[MaxPhases + 1];
  float weights[MaxPhases + 1][64];
};
template <int MaxPhases, bool Shared, int BankId = 0> class CoefficientBank {
 public:
  template <class Prepare> bool Init(int, int, double, Prepare prepare) {
    prepare(table_); return true;
  }
  const Coefficients<MaxPhases>& table() const { return table_; }
 private:
  Coefficients<MaxPhases> table_;
};
// Shared banks are for one fixed rate/delay pair per (MaxPhases, BankId).
// Only immutable coefficients are shared. Init may synchronize before audio;
// Push and Reset access no locks or shared mutable processing state.
template <int MaxPhases, int BankId> class CoefficientBank<MaxPhases, true, BankId> {
 public:
  template <class Prepare> bool Init(int input_rate, int output_rate, double delay, Prepare prepare) {
    std::call_once(once_, [&] {
      prepare(table_); input_rate_ = input_rate; output_rate_ = output_rate; delay_ = delay;
    });
    return input_rate == input_rate_ && output_rate == output_rate_ && delay == delay_;
  }
  const Coefficients<MaxPhases>& table() const { return table_; }
 private:
  static Coefficients<MaxPhases> table_;
  static std::once_flag once_;
  static int input_rate_, output_rate_;
  static double delay_;
};
template <int N, int B> Coefficients<N> CoefficientBank<N, true, B>::table_;
template <int N, int B> std::once_flag CoefficientBank<N, true, B>::once_;
template <int N, int B> int CoefficientBank<N, true, B>::input_rate_;
template <int N, int B> int CoefficientBank<N, true, B>::output_rate_;
template <int N, int B> double CoefficientBank<N, true, B>::delay_;

#if defined(__ARM_NEON) && !defined(GR1_CONVERTER_SCALAR)
inline float32x4_t NeonMla(float32x4_t acc, float32x4_t a, float32x4_t b) {
#if defined(__ARM_FEATURE_FMA)
  return vfmaq_f32(acc, a, b);
#else
  return vmlaq_f32(acc, a, b);
#endif
}
inline float32x4_t NeonMlaScalar(float32x4_t acc, float32x4_t a, float b) {
  return NeonMla(acc, a, vdupq_n_f32(b));
}
inline float NeonHorizontalSum(float32x4_t v) {
  float32x2_t sum2 = vadd_f32(vget_low_f32(v), vget_high_f32(v));
  sum2 = vpadd_f32(sum2, sum2);
  return vget_lane_f32(sum2, 0);
}
#endif

// Rational, causal, 64-tap Blackman-windowed sinc converter. Coefficients
// are prepared once; processing allocates nothing and uses integer clocks.
// When phases_ > MaxPhases, exact integer rational timing is retained while
// linearly interpolating MaxPhases + 1 L2-resident fractional-phase rows.
// Channels share one phase clock. Input before start is zero.
template <int Channels, int MaxPhases = 160, bool Shared = false, int BankId = 0>
class Converter {
public:
  bool Init(int input_rate, int output_rate, double delay) {
    if (input_rate <= 0 || output_rate <= 0 || MaxPhases < 1) return false;
    in_rate_ = input_rate;
    out_rate_ = output_rate;
    delay_ = delay;
    int a = input_rate, b = output_rate;
    while (b) {
      int r = a % b;
      a = b;
      b = r;
    }
    phases_ = output_rate / a;
    interpolated_ = phases_ > MaxPhases;
    const int64_t delay_num = std::llround(delay * static_cast<double>(output_rate));
    exact_delay_ = std::abs(static_cast<double>(delay_num) / output_rate - delay) < 1e-11;
    if (exact_delay_) {
      int64_t q = -delay_num / output_rate;
      int64_t r = -delay_num % output_rate;
      if (r < 0) { r += output_rate; --q; }
      base_first_offset_ = static_cast<int>(q) - 31;
      delay_rem_num_ = static_cast<int>(r);
    } else {
      base_first_offset_ = 0;
      delay_rem_num_ = 0;
    }
    inv_out_rate_ = 1.0 / static_cast<double>(output_rate);
    phase_scale_ = static_cast<float>(static_cast<double>(MaxPhases) / static_cast<double>(output_rate));
    input_count_ = output_count_ = 0;
    next_whole_ = remainder_ = phase_ = 0;
    whole_step_ = input_rate / output_rate;
    remainder_step_ = input_rate % output_rate;
    std::memset(history_, 0, sizeof(history_));
    return coefficients_.Init(input_rate, output_rate, delay, [&](Coefficients<MaxPhases>& table) {
      const double cutoff = 0.94 * std::min(1.0, double(output_rate) / input_rate);
      const auto build_row = [&](int row, double fraction) {
        double sum = 0;
        for (int j = 0; j < 64; ++j) {
          const double x = j - 31 - fraction;
          const double sinc = std::abs(x) < 1e-12
                                  ? cutoff
                                  : std::sin(kPi * cutoff * x) / (kPi * x);
          const double window = 0.42 + 0.5 * std::cos(kPi * x / 32) +
                                0.08 * std::cos(2 * kPi * x / 32);
          table.weights[row][j] = static_cast<float>(sinc * window);
          sum += table.weights[row][j];
        }
        for (int j = 0; j < 64; ++j)
          table.weights[row][j] = static_cast<float>(table.weights[row][j] / sum);
      };
      if (!interpolated_) {
        for (int p = 0; p < phases_; ++p) {
          const double center =
              double(int64_t(p) * input_rate % output_rate) / output_rate - delay;
          table.first_offset[p] = static_cast<int>(std::floor(center)) - 31;
          build_row(p, center - std::floor(center));
        }
      } else {
        for (int p = 0; p <= MaxPhases; ++p) {
          table.first_offset[p] = 0;
          build_row(p, static_cast<double>(p) / static_cast<double>(MaxPhases));
        }
      }
    });
  }
  template <class Emit> void Push(const float *frame, Emit emit) {
    const unsigned slot = static_cast<unsigned>(input_count_) & 127;
    for (int ch = 0; ch < Channels; ++ch)
      history_[ch][slot] = history_[ch][slot + 128] = frame[ch];
    ++input_count_;
    if (in_rate_ == out_rate_) {
      // At 48 kHz there is no rate conversion or low-pass coloration.
      float result[Channels] = {};
      int64_t n =
          static_cast<int64_t>(input_count_) - 1 - static_cast<int64_t>(delay_);
      if (n >= 0)
        for (int ch = 0; ch < Channels; ++ch)
          result[ch] = history_[ch][n % 128];
      emit(result);
      ++output_count_;
      return;
    }
    const auto& table = coefficients_.table();
    for (;;) {
      int64_t first;
      const float* w0;
      const float* w1 = nullptr;
      float alpha = 0.0f;
      if (!interpolated_) {
        first = next_whole_ + table.first_offset[phase_];
        if (first + 63 >= static_cast<int64_t>(input_count_))
          break;
        w0 = table.weights[phase_];
      } else {
        int offset;
        float pos;
        if (exact_delay_) {
          int r = remainder_ + delay_rem_num_;
          offset = base_first_offset_;
          if (r >= out_rate_) { r -= out_rate_; ++offset; }
          pos = static_cast<float>(r) * phase_scale_;
        } else {
          const double center = static_cast<double>(remainder_) * inv_out_rate_ - delay_;
          const double fl = std::floor(center);
          offset = static_cast<int>(fl) - 31;
          pos = static_cast<float>((center - fl) * static_cast<double>(MaxPhases));
        }
        first = next_whole_ + offset;
        if (first + 63 >= static_cast<int64_t>(input_count_))
          break;
        int idx = static_cast<int>(pos);
        if (idx >= MaxPhases) idx = MaxPhases - 1;
        alpha = std::max(0.0f, pos - static_cast<float>(idx));
        w0 = table.weights[idx];
        w1 = table.weights[idx + 1];
      }
      float result[Channels] = {};
      if (first >= 0) {
        const unsigned start = static_cast<unsigned>(first) & 127;
#if defined(__ARM_NEON) && !defined(GR1_CONVERTER_SCALAR)
        if constexpr (Channels == 2) {
          const float* h0 = &history_[0][start];
          const float* h1 = &history_[1][start];
          float32x4_t acc0_a = vdupq_n_f32(0.0f), acc0_b = vdupq_n_f32(0.0f);
          float32x4_t acc1_a = vdupq_n_f32(0.0f), acc1_b = vdupq_n_f32(0.0f);
          if (!interpolated_) {
            for (int j = 0; j < 64; j += 8) {
              const float32x4_t wa = vld1q_f32(w0 + j);
              const float32x4_t wb = vld1q_f32(w0 + j + 4);
              acc0_a = NeonMla(acc0_a, vld1q_f32(h0 + j), wa);
              acc1_a = NeonMla(acc1_a, vld1q_f32(h1 + j), wa);
              acc0_b = NeonMla(acc0_b, vld1q_f32(h0 + j + 4), wb);
              acc1_b = NeonMla(acc1_b, vld1q_f32(h1 + j + 4), wb);
            }
          } else {
            for (int j = 0; j < 64; j += 8) {
              const float32x4_t w0_a = vld1q_f32(w0 + j);
              const float32x4_t wa = NeonMlaScalar(w0_a, vsubq_f32(vld1q_f32(w1 + j), w0_a), alpha);
              const float32x4_t w0_b = vld1q_f32(w0 + j + 4);
              const float32x4_t wb = NeonMlaScalar(w0_b, vsubq_f32(vld1q_f32(w1 + j + 4), w0_b), alpha);
              acc0_a = NeonMla(acc0_a, vld1q_f32(h0 + j), wa);
              acc1_a = NeonMla(acc1_a, vld1q_f32(h1 + j), wa);
              acc0_b = NeonMla(acc0_b, vld1q_f32(h0 + j + 4), wb);
              acc1_b = NeonMla(acc1_b, vld1q_f32(h1 + j + 4), wb);
            }
          }
          result[0] = NeonHorizontalSum(vaddq_f32(acc0_a, acc0_b));
          result[1] = NeonHorizontalSum(vaddq_f32(acc1_a, acc1_b));
        } else
#endif
        {
          if (!interpolated_) {
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC unroll 16
#endif
            for (int j = 0; j < 64; ++j)
              for (int ch = 0; ch < Channels; ++ch)
                result[ch] += history_[ch][start + j] * w0[j];
          } else {
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC unroll 16
#endif
            for (int j = 0; j < 64; ++j) {
              const float w = w0[j] + alpha * (w1[j] - w0[j]);
              for (int ch = 0; ch < Channels; ++ch)
                result[ch] += history_[ch][start + j] * w;
            }
          }
        }
      } else {
        // Preserve the startup zero-padding and accumulation order.
        for (int j = 0; j < 64; ++j) {
          const int64_t n = first + j;
          if (n >= 0) {
            const float w = interpolated_ ? (w0[j] + alpha * (w1[j] - w0[j])) : w0[j];
            for (int ch = 0; ch < Channels; ++ch)
              result[ch] += history_[ch][n % 128] * w;
          }
        }
      }
      emit(result);
      ++output_count_;
      next_whole_ += whole_step_;
      remainder_ += remainder_step_;
      if (remainder_ >= out_rate_) { remainder_ -= out_rate_; ++next_whole_; }
      if (!interpolated_ && ++phase_ == phases_) phase_ = 0;
    }
  }
  void Reset() {
    input_count_ = output_count_ = 0;
    next_whole_ = remainder_ = phase_ = 0;
    std::memset(history_, 0, sizeof(history_));
  }
  uint64_t outputs() const { return output_count_; }

private:
  int in_rate_, out_rate_, phases_;
  int whole_step_, remainder_step_, remainder_, phase_;
  int base_first_offset_ = 0, delay_rem_num_ = 0;
  bool interpolated_ = false, exact_delay_ = false;
  int64_t next_whole_;
  double delay_, inv_out_rate_ = 0.0;
  float phase_scale_ = 0.0f;
  uint64_t input_count_, output_count_;
  float history_[Channels][256];
  CoefficientBank<MaxPhases, Shared, BankId> coefficients_;
};

} // namespace gr1_dsp
#endif
