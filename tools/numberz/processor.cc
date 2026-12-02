#include "processor.h"
#include <new>
#define API extern "C" __attribute__((visibility("default")))
API uint32_t gr1_numberz_abi() { return 1; }
API void* gr1_numberz_create() {
  auto* p = new (std::nothrow) gr1_numberz::Processor;
  if (p && p->Init()) return p;
  delete p;
  return nullptr;
}
API void gr1_numberz_destroy(void* p) { delete static_cast<gr1_numberz::Processor*>(p); }
API int gr1_numberz_load(void* p, const uint8_t* data, uint32_t size) {
  return p && static_cast<gr1_numberz::Processor*>(p)->Load(data, size);
}
API int gr1_numberz_pots(void* p, float a, float b, float c) {
  return p && static_cast<gr1_numberz::Processor*>(p)->Pots(a, b, c);
}
API int gr1_numberz_process(void* p, const float* input, float* output, uint32_t frames, float mix) {
  return p && static_cast<gr1_numberz::Processor*>(p)->Process(input, output, frames, mix);
}
API uint64_t gr1_numberz_clock(void* p) {
  return p ? static_cast<gr1_numberz::Processor*>(p)->virtual_frames() : 0;
}
