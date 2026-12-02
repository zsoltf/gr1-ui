/* GR-1 NES worker. SPDX-License-Identifier: MIT
 * FCEUmm runs here, never in the process which owns the proprietary synth.
 * stdin: bounded ROM length + bytes, then one NES button mask per frame; bit31 adds 16 sound-tool RAM bytes.
 * stdout: G1F2 handshake, then sample count + frame generation + mono f32 PCM.
 * The RGBA frame uses one anonymous shared-memory buffer (inherited fd 3).
 * All integers and floats on the wire are little endian. No audio device opens.
 */
#define _GNU_SOURCE
#define _POSIX_C_SOURCE 200809L
#include <dlfcn.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/mman.h>
#include <stdatomic.h>
#include "libretro.h"
#ifdef __linux__
#include <sched.h>
#endif

static uint8_t *pixels;
static _Atomic(uint32_t) *published;
static uint32_t generation;
static float pcm[2048];
static unsigned count, buttons, pixel_format;
static int wire;
static bool invalid;
static struct retro_game_info_ext content;

static bool transfer(int fd, void *bytes, size_t n, bool output) {
    uint8_t *p = bytes;
    while (n) {
        ssize_t done = output ? write(fd, p, n) : read(fd, p, n);
        if (done <= 0) return false;
        n -= (size_t)done;
        p += done;
    }
    return true;
}
static bool word(uint32_t *v, bool output) {
    uint8_t b[4];
    if (output) for (unsigned i = 0; i < 4; i++) b[i] = *v >> (8 * i);
    if (!transfer(output ? wire : 0, b, 4, output)) return false;
    if (!output) *v = (uint32_t)b[0] | (uint32_t)b[1] << 8 | (uint32_t)b[2] << 16 | (uint32_t)b[3] << 24;
    return true;
}
static bool environment(unsigned cmd, void *data) {
    switch (cmd) {
    case RETRO_ENVIRONMENT_GET_GAME_INFO_EXT:
        *(const struct retro_game_info_ext **)data = &content;
        return true;
    case RETRO_ENVIRONMENT_GET_VARIABLE: {
        struct retro_variable *v = data;
        v->value = NULL;
        if (!strcmp(v->key, "fceumm_sndrate_hint")) v->value = "44KHz";
        else if (!strcmp(v->key, "fceumm_sndquality")) v->value = "High";
        else if (!strcmp(v->key, "fceumm_ramstate")) v->value = "$00";
        else if (!strcmp(v->key, "fceumm_region")) {
            const uint8_t *h = content.data;
            bool nes2 = (h[7] & 12) == 8;
            v->value = (nes2 ? (h[12] & 3) == 1 : (h[9] & 1) != 0) ? "PAL" : "NTSC";
        }
        else if (!strcmp(v->key, "fceumm_overscan") || !strcmp(v->key, "fceumm_hdpacks") ||
                 !strcmp(v->key, "fceumm_ntsc_filter")) v->value = "disabled";
        else if (!strncmp(v->key, "fceumm_overscan_", 16)) v->value = "0";
        return v->value != NULL;
    }
    case RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE:
        *(bool *)data = false;
        return true;
    case RETRO_ENVIRONMENT_SET_PIXEL_FORMAT:
        pixel_format = *(enum retro_pixel_format *)data;
        return pixel_format <= RETRO_PIXEL_FORMAT_RGB565;
    case RETRO_ENVIRONMENT_GET_CAN_DUPE:
        *(bool *)data = true;
        return true;
    default: return false;
    }
}
static void video(const void *data, unsigned width, unsigned height, size_t pitch) {
    if (!data) return; /* Repeat the preceding picture. */
    unsigned bytes = pixel_format == RETRO_PIXEL_FORMAT_XRGB8888 ? 4 : 2;
    if (data == RETRO_HW_FRAME_BUFFER_VALID || width != 256 || height != 240 || pitch < width * bytes) {
        invalid = true;
        return;
    }
    for (unsigned y = 0; y < height; y++) for (unsigned x = 0; x < width; x++) {
        const uint8_t *src = (const uint8_t *)data + y * pitch + x * bytes;
        uint8_t *dst = pixels + (y * 256 + x) * 4;
        uint32_t color = 0;
        memcpy(&color, src, bytes);
        if (bytes == 4) { dst[0] = color >> 16; dst[1] = color >> 8; dst[2] = color; }
        else {
            unsigned r = color >> (pixel_format == RETRO_PIXEL_FORMAT_RGB565 ? 11 : 10) & 31;
            unsigned g = color >> 5 & (pixel_format == RETRO_PIXEL_FORMAT_RGB565 ? 63 : 31);
            unsigned b = color & 31;
            dst[0] = (r << 3) | (r >> 2);
            dst[1] = pixel_format == RETRO_PIXEL_FORMAT_RGB565 ? (g << 2) | (g >> 4) : (g << 3) | (g >> 2);
            dst[2] = (b << 3) | (b >> 2);
        }
        dst[3] = 255;
    }
}
static void audio(int16_t left, int16_t right) {
    if (count == 2048) { invalid = true; return; }
    pcm[count++] = ((float)left + (float)right) / 65536.f;
}
static size_t audio_batch(const int16_t *data, size_t n) {
    for (size_t i = 0; i < n; i++) audio(data[i * 2], data[i * 2 + 1]);
    return n;
}
static void poll_input(void) {}
static int16_t input(unsigned port, unsigned device, unsigned index, unsigned id) {
    (void)index;
    if (port || device != RETRO_DEVICE_JOYPAD) return 0;
    unsigned bit;
    switch (id) {
    case RETRO_DEVICE_ID_JOYPAD_A: bit = 1; break;
    case RETRO_DEVICE_ID_JOYPAD_B: bit = 2; break;
    case RETRO_DEVICE_ID_JOYPAD_SELECT: bit = 4; break;
    case RETRO_DEVICE_ID_JOYPAD_START: bit = 8; break;
    case RETRO_DEVICE_ID_JOYPAD_UP: bit = 16; break;
    case RETRO_DEVICE_ID_JOYPAD_DOWN: bit = 32; break;
    case RETRO_DEVICE_ID_JOYPAD_LEFT: bit = 64; break;
    case RETRO_DEVICE_ID_JOYPAD_RIGHT: bit = 128; break;
    default: return 0;
    }
    return (buttons & bit) != 0;
}
int main(int argc, char **argv) {
    if (argc != 3) return 2;
    void *shared = mmap(NULL, 4 + 256 * 240 * 4, PROT_READ | PROT_WRITE, MAP_SHARED, atoi(argv[2]), 0);
    if (shared == MAP_FAILED) return 14;
    published = shared; pixels = (uint8_t *)shared + 4;
#ifdef __linux__
    /* The synth pins the display to CPU 0. Only this child may use other CPUs. */
    cpu_set_t allowed; CPU_ZERO(&allowed);
    long cpus = sysconf(_SC_NPROCESSORS_ONLN);
    for (long cpu = 0; cpu < cpus && cpu < CPU_SETSIZE; cpu++) CPU_SET(cpu, &allowed);
    if (cpus < 1 || sched_setaffinity(0, sizeof(allowed), &allowed)) return 13;
#endif
    wire = dup(1);
    if (wire < 0 || dup2(2, 1) < 0) return 3; /* Core printf cannot corrupt PCM. */
    uint32_t length;
    if (!word(&length, false) || length < 16 || length > 8 * 1024 * 1024) return 4;
    uint8_t *rom = malloc(length);
    if (!rom || !transfer(0, rom, length, false)) return 5;
    content.full_path = "GR1.nes";
    content.dir = ".";
    content.name = "GR1";
    content.ext = "nes";
    content.data = rom;
    content.size = length;
    content.persistent_data = true;
    void *library = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!library) { fprintf(stderr, "NES core: %s\n", dlerror()); return 6; }
#define API(name) __typeof__(&name) p_##name = dlsym(library, #name); if (!p_##name) return 7
    API(retro_set_environment); API(retro_set_video_refresh); API(retro_set_audio_sample);
    API(retro_set_audio_sample_batch); API(retro_set_input_poll); API(retro_set_input_state);
    API(retro_init); API(retro_load_game); API(retro_get_system_av_info); API(retro_run);
    API(retro_unload_game); API(retro_deinit);
    API(retro_get_memory_data); API(retro_get_memory_size);
    p_retro_set_environment(environment); p_retro_set_video_refresh(video);
    p_retro_set_audio_sample(audio); p_retro_set_audio_sample_batch(audio_batch);
    p_retro_set_input_poll(poll_input); p_retro_set_input_state(input); p_retro_init();
    struct retro_game_info game = {content.full_path, rom, length, NULL};
    if (!p_retro_load_game(&game)) return 8;
    struct retro_system_av_info av;
    p_retro_get_system_av_info(&av);
    if (av.timing.sample_rate != 44100. || av.geometry.base_width != 256 || av.geometry.base_height != 240) return 9;
    if (!transfer(wire, "G1F2", 4, true)) return 10;
    while (word(&buttons, false)) {
        if (buttons & 0x80000000u) {
            uint8_t params[16];
            if (!transfer(0, params, sizeof(params), false)) return 15;
            uint8_t *ram = p_retro_get_memory_data(RETRO_MEMORY_SYSTEM_RAM);
            if (!ram || p_retro_get_memory_size(RETRO_MEMORY_SYSTEM_RAM) < 0x610) return 16;
            memcpy(ram + 0x600, params, sizeof(params));
            buttons &= 255;
        }
        count = 0; invalid = false;
        p_retro_run();
        if (invalid || !count) return 11;
        uint32_t n = count;
        atomic_store_explicit(published, ++generation, memory_order_release);
        if (!word(&n, true) || !word(&generation, true)) break;
        uint8_t audio_wire[sizeof(pcm)];
        for (unsigned i = 0; i < count; i++) {
            uint32_t bits; memcpy(&bits, &pcm[i], 4);
            for (unsigned b = 0; b < 4; b++) audio_wire[i * 4 + b] = bits >> (b * 8);
        }
        if (!transfer(wire, audio_wire, count * 4, true)) return 12;
    }
    p_retro_unload_game(); p_retro_deinit(); dlclose(library); free(rom);
    return 0;
}
