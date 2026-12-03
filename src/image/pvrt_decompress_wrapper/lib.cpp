/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
#include "../../../vendor/PVRTDecompress/PVRTDecompress.cpp"

#include <algorithm>
#include <thread>
#include <vector>

namespace {

// Same work as the row-of-words loop inside pvrtcDecompress(), restricted to
// [word_y_begin, word_y_end). Two iterations of that loop never write the same
// output pixel: iteration (wordY, wordX) fills one quadrant of each of the
// four words it decodes, and every quadrant of every word belongs to exactly
// one iteration. That makes splitting the rows across threads race-free.
void pvrtc_decompress_rows(const uint8_t *compressed_data, pvr::Pixel32 *out,
                           uint32_t width, uint32_t height, uint8_t bpp,
                           int32_t word_y_begin, int32_t word_y_end) {
  uint32_t word_width = 4;
  uint32_t word_height = 4;
  if (bpp == 2) {
    word_width = 8;
  }

  const uint32_t *word_members = (const uint32_t *)compressed_data;
  pvr::Pixel32 *out_data = out;

  const int num_x_words = (int)(width / word_width);
  const int num_y_words = (int)(height / word_height);

  pvr::PVRTCWordIndices indices;
  std::vector<pvr::Pixel32> pixels(word_width * word_height *
                                   sizeof(pvr::Pixel32));

  for (int32_t word_y = word_y_begin; word_y < word_y_end; word_y++) {
    for (int32_t word_x = -1; word_x < num_x_words - 1; word_x++) {
      indices.P[0] = (int)pvr::wrapWordIndex(num_x_words, word_x);
      indices.P[1] = (int)pvr::wrapWordIndex(num_y_words, word_y);
      indices.Q[0] = (int)pvr::wrapWordIndex(num_x_words, word_x + 1);
      indices.Q[1] = (int)pvr::wrapWordIndex(num_y_words, word_y);
      indices.R[0] = (int)pvr::wrapWordIndex(num_x_words, word_x);
      indices.R[1] = (int)pvr::wrapWordIndex(num_y_words, word_y + 1);
      indices.S[0] = (int)pvr::wrapWordIndex(num_x_words, word_x + 1);
      indices.S[1] = (int)pvr::wrapWordIndex(num_y_words, word_y + 1);

      const uint32_t word_offsets[4] = {
          pvr::TwiddleUV(num_x_words, num_y_words, indices.P[0], indices.P[1]) *
              2,
          pvr::TwiddleUV(num_x_words, num_y_words, indices.Q[0], indices.Q[1]) *
              2,
          pvr::TwiddleUV(num_x_words, num_y_words, indices.R[0], indices.R[1]) *
              2,
          pvr::TwiddleUV(num_x_words, num_y_words, indices.S[0], indices.S[1]) *
              2,
      };

      pvr::PVRTCWord P, Q, R, S;
      P.colorData = (uint32_t)word_members[word_offsets[0] + 1];
      P.modulationData = (uint32_t)word_members[word_offsets[0]];
      Q.colorData = (uint32_t)word_members[word_offsets[1] + 1];
      Q.modulationData = (uint32_t)word_members[word_offsets[1]];
      R.colorData = (uint32_t)word_members[word_offsets[2] + 1];
      R.modulationData = (uint32_t)word_members[word_offsets[2]];
      S.colorData = (uint32_t)word_members[word_offsets[3] + 1];
      S.modulationData = (uint32_t)word_members[word_offsets[3]];

      pvr::pvrtcGetDecompressedPixels(P, Q, R, S, pixels.data(), bpp);
      pvr::mapDecompressedData(out_data, width, pixels.data(), indices, bpp);
    }
  }
}

} // namespace

extern "C" {

uint32_t PomeHLE_decompress_pvrtc(const void *pvrtc_data, bool is_2bit,
                                  uint32_t width, uint32_t height,
                                  uint8_t *rgba_data) {
  return pvr::PVRTDecompressPVRTC(pvrtc_data, is_2bit, width, height,
                                  rgba_data);
}

// Like PomeHLE_decompress_pvrtc(), but spreads the row-of-words loop over up
// to `max_threads` threads. Used for big PVRTC textures: a 2048x2048 4bpp
// atlas takes tens of milliseconds to decode on one core, which shows up as a
// visible hitch the first time a game loads a new model or boss.
//
// Returns the same value as the single-threaded call: the number of compressed
// bytes consumed.
uint32_t PomeHLE_decompress_pvrtc_mt(const void *pvrtc_data, bool is_2bit,
                                     uint32_t width, uint32_t height,
                                     uint8_t *rgba_data, uint32_t max_threads) {
  // The single-threaded entry point pads dimensions below the PVRTC minimum;
  // leave that case (and tiny textures) to it rather than duplicating the
  // buffer juggling here.
  const uint32_t min_width = is_2bit ? 16u : 8u;
  const uint32_t word_width = is_2bit ? 8u : 4u;
  const uint32_t word_height = 4u;
  // The decompressor iterates wordY over [-1, num_y_words - 1).
  const int num_x_words = (int)(width / word_width);
  const int num_y_words = (int)(height / word_height);
  const int32_t row_begin = -1;
  const int32_t row_end = num_y_words - 1;
  const int row_count = row_end - row_begin;

  const uint32_t threads = std::min<uint32_t>(max_threads, (uint32_t)row_count);
  // One row per thread would spend more time on thread setup than on work, and
  // very small textures are not worth the hand-off at all.
  if (width < min_width || height < 8 || threads <= 1 || row_count < 8 ||
      (uint64_t)word_width * word_height * num_x_words * num_y_words <
          64 * 64) {
    return pvr::PVRTDecompressPVRTC(pvrtc_data, is_2bit, width, height,
                                    rgba_data);
  }

  const uint8_t bpp = is_2bit ? 2 : 4;
  const uint8_t *compressed = (const uint8_t *)pvrtc_data;
  pvr::Pixel32 *out = (pvr::Pixel32 *)rgba_data;

  std::vector<std::thread> workers;
  workers.reserve(threads - 1);
  const int chunk = (row_count + (int)threads - 1) / (int)threads;
  int32_t chunk_begin = row_begin;
  for (uint32_t i = 1; i < threads && chunk_begin < row_end; i++) {
    const int32_t chunk_end = std::min<int32_t>(chunk_begin + chunk, row_end);
    workers.emplace_back(pvrtc_decompress_rows, compressed, out, width, height,
                         bpp, chunk_begin, chunk_end);
    chunk_begin = chunk_end;
  }
  // The remaining rows are done on the calling thread, which is normally the
  // frame thread waiting for the upload anyway.
  pvrtc_decompress_rows(compressed, out, width, height, bpp, chunk_begin,
                        row_end);

  for (auto &worker : workers) {
    worker.join();
  }

  return width * height / (word_width / 2);
}

} // extern "C"
