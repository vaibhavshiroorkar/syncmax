// C interface of spikes/ios_fileprovider/core (src/lib.rs). Keep in step by hand.
#pragma once
#include <stdint.h>

typedef struct {
    uint64_t bytes;
    uint64_t chunks;
    int32_t status; // 0 ok, 1 bad path argument, 2 I/O error
} SpikeChunkResult;

SpikeChunkResult spike_chunk_file(const char *path);
uint64_t spike_footprint_peak(void);
