// SPDX-License-Identifier: Apache-2.0
#ifndef FLX_COPY_BLOB_H
#define FLX_COPY_BLOB_H

#include <stddef.h>
#include <stdint.h>

const uint8_t *flx_ui_copy_lzma_ptr(void);
size_t flx_ui_copy_lzma_len(void);
const uint8_t *flx_ui_copy_waves_lzma_ptr(void);
size_t flx_ui_copy_waves_lzma_len(void);
const uint8_t *flx_brand_icons_lzma_ptr(void);
size_t flx_brand_icons_lzma_len(void);

#endif
