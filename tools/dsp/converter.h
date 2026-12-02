#ifndef GR1_DSP_CONVERTER_H_
#define GR1_DSP_CONVERTER_H_
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <mutex>
namespace gr1_dsp {
constexpr double kPi = 3.14159265358979323846;
template <int MaxPhases> struct Coefficients {
  int first_offset[MaxPhases];
  float weights[MaxPhases][64];
};
template <int MaxPhases, bool Shared> class CoefficientBank {
 public:
  template <class Prepare> bool Init(int, int, double, Prepare prepare) {
    prepare(table_); return true;
  }
  const Coefficients<MaxPhases>& table() const { return table_; }
 private:
  Coefficients<MaxPhases> table_;
};
// Shared banks are for one fixed rate/delay pair per MaxPhases specialization.
// Only immutable coefficients are shared. Init may synchronize before audio;
// Push and Reset access no locks or shared mutable processing state.
template <int MaxPhases> class CoefficientBank<MaxPhases, true> {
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
template <int N> Coefficients<N> CoefficientBank<N, true>::table_;
template <int N> std::once_flag CoefficientBank<N, true>::once_;
template <int N> int CoefficientBank<N, true>::input_rate_;
template <int N> int CoefficientBank<N, true>::output_rate_;
template <int N> double CoefficientBank<N, true>::delay_;
// Rational, causal, 64-tap Blackman-windowed sinc converter. Coefficients
// are prepared once; processing allocates nothing and uses integer clocks.
// Channels share one phase clock. Input before start is zero.
template <int Channels, int MaxPhases = 160, bool Shared = false> class Converter {
public:
  bool Init(int input_rate, int output_rate, double delay) {
    if (input_rate <= 0 || output_rate <= 0) return false;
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
    if (phases_ > MaxPhases) return false;
    input_count_ = output_count_ = 0;
    next_whole_ = remainder_ = phase_ = 0;
    whole_step_ = input_rate / output_rate;
    remainder_step_ = input_rate % output_rate;
    std::memset(history_, 0, sizeof(history_));
    return coefficients_.Init(input_rate, output_rate, delay, [&](Coefficients<MaxPhases>& table) {
    double cutoff = 0.94 * std::min(1.0, double(output_rate) / input_rate);
    for (int p = 0; p < phases_; ++p) {
      double center =
          double(p * input_rate % output_rate) / output_rate - delay;
      table.first_offset[p] = static_cast<int>(std::floor(center)) - 31;
      double fraction = center - std::floor(center);
      double sum = 0;
      for (int j = 0; j < 64; ++j) {
        double x = j - 31 - fraction;
        double sinc = std::abs(x) < 1e-12
                          ? cutoff
                          : std::sin(kPi * cutoff * x) / (kPi * x);
        double window = 0.42 + 0.5 * std::cos(kPi * x / 32) +
                        0.08 * std::cos(2 * kPi * x / 32);
        table.weights[p][j] = sinc * window;
        sum += table.weights[p][j];
      }
      for (int j = 0; j < 64; ++j)
        table.weights[p][j] /= sum;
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
    for (;;) {
      // The exact rational clock advances without division in the callback.
      // Each phase's fractional floor was prepared with its coefficient row.
      const int64_t first = next_whole_ + coefficients_.table().first_offset[phase_];
      if (first + 63 >= static_cast<int64_t>(input_count_))
        break;
      float result[Channels] = {};
      // The phase cursor addresses the same prepared row without division.
      const float *weights = coefficients_.table().weights[phase_];
      if (first >= 0) {
        // Each channel has a contiguous mirrored FIR window across wrap.
        // Separate channel rows avoid deinterleaving loads while retaining
        // the exact per-channel tap/add order and semantic history.
        const unsigned start = static_cast<unsigned>(first) & 127;
        // Reduce ARM loop overhead without changing the tap/add order.
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC unroll 16
#endif
        for (int j = 0; j < 64; ++j)
          for (int ch = 0; ch < Channels; ++ch)
            result[ch] += history_[ch][start + j] * weights[j];
      } else {
        // Preserve the startup zero-padding and accumulation order exactly.
        for (int j = 0; j < 64; ++j) {
          const int64_t n = first + j;
          if (n >= 0)
            for (int ch = 0; ch < Channels; ++ch)
              result[ch] += history_[ch][n % 128] * weights[j];
        }
      }
      emit(result);
      ++output_count_;
      next_whole_ += whole_step_;
      remainder_ += remainder_step_;
      if (remainder_ >= out_rate_) { remainder_ -= out_rate_; ++next_whole_; }
      if (++phase_ == phases_) phase_ = 0;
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
  int64_t next_whole_;
  double delay_;
  uint64_t input_count_, output_count_;
  float history_[Channels][256];
  CoefficientBank<MaxPhases, Shared> coefficients_;
};

} // namespace gr1_dsp
#endif
