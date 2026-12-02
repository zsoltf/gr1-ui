// Executable audio-routing prototype. No GR-1 engine or audio device.
#include "processor.h"
#include "programs.h"
#include "../dsp/matrix.h"
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <vector>
#include <time.h>

void require(bool condition, const char* reason) {
  if (!condition) { std::fprintf(stderr, "FAIL %s\n", reason); std::exit(1); }
}
using Node = std::unique_ptr<gr1_numberz::Processor>;
Node node(unsigned program) {
  Node p(new gr1_numberz::Processor);
  require(p->Init() && p->Load(gr1_numberz::kPrograms[program], 512) && p->Pots(.5f, .5f, .5f), "processor init");
  return p;
}
std::vector<float> render(unsigned program, const std::vector<float>& input) {
  auto p = node(program); std::vector<float> output(input.size());
  require(p->Process(input.data(), output.data(), input.size() / 2), "reference render");
  return output;
}
template <size_t Inputs, size_t Outputs> void matrix_cost(bool dense) {
  gr1_dsp::Matrix<Inputs, Outputs> matrix;
  for (size_t d = 0; d < Outputs; ++d) for (size_t s = 0; s < Inputs; ++s)
    matrix.Set(d, s, dense ? 1.f / Inputs : s == d % Inputs ? 1.f : 0.f, 0);
  constexpr unsigned frames = 32768;
  std::vector<float> input(frames * Inputs);
  for (size_t i = 0; i < input.size(); ++i) input[i] = .1f * std::sin(.013f * i);
  float output[Outputs]; double cpu = 0, maximum = 0; volatile double checksum = 0;
  for (unsigned pos = 0; pos < frames; pos += 128) {
    timespec a, b; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &a);
    for (unsigned n = pos; n < pos + 128; ++n) matrix.Next(input.data() + n * Inputs, output);
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &b);
    const double us = (b.tv_sec - a.tv_sec) * 1e6 + (b.tv_nsec - a.tv_nsec) * .001;
    cpu += us; maximum = std::max(maximum, us);
    for (float v : output) { require(std::isfinite(v), "finite matrix benchmark"); checksum = checksum + v; }
  }
  std::printf("MATRIX_COST inputs=%zu outputs=%zu crosspoints=%zu dense=%d cpu_one_core_percent=%.6f max128_us=%.3f bytes=%zu checksum=%.8f\n",
              Inputs, Outputs, Inputs * Outputs, int(dense), cpu / (frames / 44100.) / 10000., maximum, sizeof(matrix), double(checksum));
}
int main() {
  gr1_dsp::Matrix<8, 6> cells;
  for (unsigned d = 0; d < 6; ++d) for (unsigned s = 0; s < 8; ++s)
    require(cells.Set(d, s, .01f * float(int(d) - int(s)), 0), "crosspoint set");
  for (unsigned s = 0; s < 8; ++s) {
    float input[8] = {}, output[6]; input[s] = 1;
    cells.Next(input, output);
    for (unsigned d = 0; d < 6; ++d)
      require(output[d] == .01f * float(int(d) - int(s)), "all48 signed crosspoints");
  }
  gr1_dsp::Matrix<2, 2> ramp;
  require(ramp.Set(0, 0, 1, 882) && ramp.Set(1, 1, 1, 0), "ramp set");
  for (unsigned i = 1; i <= 882; ++i) {
    require(ramp.Set(0, 0, 1, 882), "repeated target does not restart the ramp");
    float pair[2] = {1, -.25f}; ramp.Next(pair, pair);
    require(std::abs(pair[0] - float(i) / 882) < 1e-5f && pair[1] == -.25f, "linear ramp and stereo/in-place");
    if (i == 882) require(pair[0] == 1, "exact unity endpoint");
  }
  require(ramp.Set(0, 0, 0, 882), "mute set");
  for (unsigned i = 0; i < 882; ++i) { float in[2] = {1, 0}, out[2]; ramp.Next(in, out);
    if (i == 881) require(out[0] == 0, "exact mute endpoint"); }
  require(!ramp.Set(2, 0, 1, 0) && !ramp.Set(0, 2, 1, 0) && !ramp.Set(0, 0, NAN, 0), "invalid crosspoints rejected");
  gr1_dsp::Matrix<70, 2> wide;
  float sources70[70] = {}, destinations2[2]; sources70[69] = .25f;
  require(wide.Set(1, 69, -1, 0), "crosspoint beyond first mask word");
  wide.Next(sources70, destinations2);
  require(destinations2[0] == 0 && destinations2[1] == -.25f, "full matrix has no64-source limit");
  wide.Set(1, 69, 0, 2); wide.Next(sources70, destinations2);
  require(destinations2[1] == -.125f, "active route fades before removal");
  wide.Next(sources70, destinations2); require(destinations2[1] == 0, "route removed at exact zero");
  wide.Set(1, 69, 1, 0); wide.Next(sources70, destinations2);
  require(destinations2[1] == .25f, "removed route reactivates");
  std::puts("PASS all48 crosspoints, phase inversion,882-sample ramps, exact unity/mute and stereo/in-place");
  gr1_dsp::Matrix<2, 1> feedback;
  feedback.Set(0, 0, .25f, 0); feedback.Set(0, 1, .5f, 0);
  float previous = 0;
  for (unsigned n = 0; n < 64; ++n) {
    const float in[2] = {n ? 0.f : 1.f, previous}; float out;
    feedback.Next(in, &out);
    require(out == std::ldexp(.25f, -int(n)), "explicit previous-sample feedback"); previous = out;
  }
  std::puts("PASS causal feedback impulse recurrence; arbitrary loop stability is not claimed");

  constexpr size_t frames = 32768;
  std::vector<float> input(frames * 2);
  for (size_t n = 0; n < frames; ++n) {
    input[n * 2] = .1f * std::sin(float(n) * .071f);
    input[n * 2 + 1] = -.07f * std::cos(float(n) * .113f);
  }
  auto reference_a = render(0, input), reference_b = render(48, input);
  std::vector<float> delayed_a(input.size(), 0);
  std::copy(reference_a.begin(), reference_a.end() - 2, delayed_a.begin() + 2);
  auto serial_b = render(48, delayed_a);
  for (bool serial : {false, true}) {
    gr1_dsp::Matrix<6, 6> matrix;
    // Sources: dry L/R, A L/R, B L/R. Destinations: A L/R, B L/R, master L/R.
    matrix.Set(0, 0, 1, 0); matrix.Set(1, 1, 1, 0);
    matrix.Set(2, serial ? 2 : 0, 1, 0); matrix.Set(3, serial ? 3 : 1, 1, 0);
    matrix.Set(4, 4, serial ? 1 : .5f, 0); matrix.Set(5, 5, serial ? 1 : .5f, 0);
    if (!serial) { matrix.Set(4, 2, .5f, 0); matrix.Set(5, 3, .5f, 0); }
    auto a = node(0), b = node(48);
    float previous_a[2] = {}, previous_b[2] = {};
    float maximum_error = 0, peak = 0;
    for (size_t n = 0; n < frames; ++n) {
      float sources[6] = {input[n * 2], input[n * 2 + 1], previous_a[0], previous_a[1], previous_b[0], previous_b[1]};
      float destinations[6]; matrix.Next(sources, destinations);
      require(a->Process(destinations, previous_a, 1) && b->Process(destinations + 2, previous_b, 1), "routed processors");
      for (size_t side = 0; side < 2; ++side) {
        const float expected = !n ? 0 : serial ? serial_b[(n - 1) * 2 + side]
            : .5f * reference_a[(n - 1) * 2 + side] + .5f * reference_b[(n - 1) * 2 + side];
        const float actual = destinations[4 + side];
        require(std::isfinite(actual), "finite routed audio");
        maximum_error = std::max(maximum_error, std::abs(actual - expected));
        peak = std::max(peak, std::abs(actual));
      }
    }
    require(maximum_error < 1e-6f && peak > 1e-5f, "actual serial/parallel stereo routing oracle");
    std::printf("PASS two public NumberZ processors %s, one-sample edges, stereo error %.9g, peak %.9g\n",
                serial ? "serial" : "parallel", maximum_error, peak);
  }
  for (bool dense : {false, true}) {
    matrix_cost<18, 16>(dense); matrix_cost<20, 18>(dense);
    matrix_cost<24, 22>(dense); matrix_cost<32, 30>(dense);
  }
}
