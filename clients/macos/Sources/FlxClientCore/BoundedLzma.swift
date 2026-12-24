// SPDX-License-Identifier: Apache-2.0

import Compression
import Foundation

/// Bounded native Apple `Compression` streaming LZMA decompressor (RSI #20).
/// Strictly caps total decoded output at `maxOutputBytes` to defeat decompression bombs.
public enum BoundedLzma {
    public static func decompress(_ compressed: Data, maxOutputBytes: Int) -> Data? {
        guard !compressed.isEmpty, maxOutputBytes > 0 else { return nil }
        let dummySrc = UnsafeMutablePointer<UInt8>.allocate(capacity: 1)
        let dummyDst = UnsafeMutablePointer<UInt8>.allocate(capacity: 1)
        defer {
            dummySrc.deallocate()
            dummyDst.deallocate()
        }
        var stream = compression_stream(
            dst_ptr: dummyDst,
            dst_size: 0,
            src_ptr: UnsafePointer(dummySrc),
            src_size: 0,
            state: nil
        )
        guard compression_stream_init(&stream, COMPRESSION_STREAM_DECODE, COMPRESSION_LZMA) == COMPRESSION_STATUS_OK else {
            return nil
        }
        defer { compression_stream_destroy(&stream) }

        let chunkSize = min(16_384, maxOutputBytes)
        var chunk = [UInt8](repeating: 0, count: chunkSize)
        var output = Data()
        output.reserveCapacity(min(compressed.count * 4, maxOutputBytes))

        let ok: Bool = compressed.withUnsafeBytes { rawBuf in
            guard let base = rawBuf.bindMemory(to: UInt8.self).baseAddress else { return false }
            stream.src_ptr = base
            stream.src_size = rawBuf.count

            while true {
                let status: compression_status = chunk.withUnsafeMutableBufferPointer { dstBuf in
                    guard let dstBase = dstBuf.baseAddress else { return COMPRESSION_STATUS_ERROR }
                    stream.dst_ptr = dstBase
                    stream.dst_size = dstBuf.count
                    return compression_stream_process(&stream, Int32(COMPRESSION_STREAM_FINALIZE.rawValue))
                }
                let produced = chunkSize - stream.dst_size
                if produced > 0 {
                    if output.count + produced > maxOutputBytes {
                        return false
                    }
                    output.append(contentsOf: chunk[0..<produced])
                }
                if status == COMPRESSION_STATUS_END {
                    return true
                }
                if status != COMPRESSION_STATUS_OK {
                    return false
                }
                if produced == 0 && stream.src_size == 0 {
                    return false
                }
            }
        }
        return ok ? output : nil
    }
}
