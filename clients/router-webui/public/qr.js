/*
 * flx Router Web Console — Minimal Pure-SVG QR Code Generator (Byte Mode, ECC L)
 * Auto-selects Version 4-L (<= 76 bytes, 33x33) or Version 11-L (<= 319 bytes, 61x61)
 * so full-length `flx://pair?...` URIs encode losslessly with zero external dependencies.
 * Strict ES2017.
 */
(function (root) {
  'use strict';

  var GF_EXP = new Array(512);
  var GF_LOG = new Array(256);
  (function initGalois() {
    var x = 1;
    var i;
    for (i = 0; i < 255; i += 1) {
      GF_EXP[i] = x;
      GF_LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (i = 255; i < 512; i += 1) {
      GF_EXP[i] = GF_EXP[i - 255];
    }
  })();

  function gfMul(a, b) {
    if (a === 0 || b === 0) return 0;
    return GF_EXP[GF_LOG[a] + GF_LOG[b]];
  }

  function rsGeneratorPoly(degree) {
    var poly = [1];
    var i;
    var j;
    for (i = 0; i < degree; i += 1) {
      var next = new Array(poly.length + 1);
      for (j = 0; j < next.length; j += 1) next[j] = 0;
      var rootVal = GF_EXP[i];
      for (j = 0; j < poly.length; j += 1) {
        next[j] ^= poly[j];
        next[j + 1] ^= gfMul(poly[j], rootVal);
      }
      poly = next;
    }
    return poly;
  }

  function rsRemainder(data, ecLen) {
    var gen = rsGeneratorPoly(ecLen);
    var res = new Array(ecLen);
    var i;
    var j;
    for (i = 0; i < ecLen; i += 1) res[i] = 0;
    for (i = 0; i < data.length; i += 1) {
      var factor = data[i] ^ res[0];
      res.shift();
      res.push(0);
      for (j = 0; j < ecLen; j += 1) {
        res[j] ^= gfMul(gen[j + 1], factor);
      }
    }
    return res;
  }

  function versionInfoBits(ver) {
    var d = ver << 12;
    var rem = d;
    var i;
    for (i = 17; i >= 12; i -= 1) {
      if ((rem >> i) & 1) rem ^= 0x1f25 << (i - 12);
    }
    return d | rem;
  }

  function encodeQr(text) {
    var s = String(text || '');
    var rawBytes = [];
    var i;
    for (i = 0; i < s.length && rawBytes.length < 319; i += 1) {
      rawBytes.push(s.charCodeAt(i) & 0xff);
    }

    /* Version 4-L: 33x33, 1 block of 80 data + 20 EC; Version 11-L: 61x61, 4 blocks of 81 data + 20 EC */
    var useV11 = rawBytes.length > 76;
    var version = useV11 ? 11 : 4;
    var size = useV11 ? 61 : 33;
    var totalDataCw = useV11 ? 324 : 80;
    var numBlocks = useV11 ? 4 : 1;
    var blockDataCw = useV11 ? 81 : 80;
    var ecPerBlock = 20;
    var lenBits = useV11 ? 16 : 8;

    var bits = [];
    function pushBits(val, count) {
      var b;
      for (b = count - 1; b >= 0; b -= 1) {
        bits.push((val >> b) & 1);
      }
    }

    pushBits(4, 4); /* Byte mode */
    pushBits(rawBytes.length, lenBits);
    for (i = 0; i < rawBytes.length; i += 1) pushBits(rawBytes[i], 8);
    pushBits(0, 4); /* Terminator */
    while (bits.length % 8 !== 0) bits.push(0);

    var data = [];
    for (i = 0; i < bits.length; i += 8) {
      var val = 0;
      var k;
      for (k = 0; k < 8; k += 1) val = (val << 1) | bits[i + k];
      data.push(val);
    }
    var padToggle = 0;
    while (data.length < totalDataCw) {
      data.push(padToggle === 0 ? 0xec : 0x11);
      padToggle = 1 - padToggle;
    }

    var dataBlocks = [];
    var ecBlocks = [];
    var blk;
    for (blk = 0; blk < numBlocks; blk += 1) {
      var slice = data.slice(blk * blockDataCw, (blk + 1) * blockDataCw);
      dataBlocks.push(slice);
      ecBlocks.push(rsRemainder(slice, ecPerBlock));
    }
    var codewords = [];
    for (i = 0; i < blockDataCw; i += 1) {
      for (blk = 0; blk < numBlocks; blk += 1) codewords.push(dataBlocks[blk][i]);
    }
    for (i = 0; i < ecPerBlock; i += 1) {
      for (blk = 0; blk < numBlocks; blk += 1) codewords.push(ecBlocks[blk][i]);
    }

    var grid = [];
    var reserved = [];
    var r;
    var c;
    for (r = 0; r < size; r += 1) {
      grid[r] = new Array(size);
      reserved[r] = new Array(size);
      for (c = 0; c < size; c += 1) {
        grid[r][c] = 0;
        reserved[r][c] = false;
      }
    }

    function setMod(row, col, dark) {
      if (row < 0 || col < 0 || row >= size || col >= size) return;
      grid[row][col] = dark ? 1 : 0;
      reserved[row][col] = true;
    }

    function drawFinder(top, left) {
      var dr;
      var dc;
      for (dr = -1; dr <= 7; dr += 1) {
        for (dc = -1; dc <= 7; dc += 1) {
          var inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
          var dark = inOuter && (
            dr === 0 || dr === 6 || dc === 0 || dc === 6 ||
            (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4)
          );
          setMod(top + dr, left + dc, dark);
        }
      }
    }

    function drawAlignment(cr, cc) {
      var dr;
      var dc;
      for (dr = -2; dr <= 2; dr += 1) {
        for (dc = -2; dc <= 2; dc += 1) {
          var dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
          setMod(cr + dr, cc + dc, dark);
        }
      }
    }

    drawFinder(0, 0);
    drawFinder(0, size - 7);
    drawFinder(size - 7, 0);

    var alignCenters = useV11 ? [6, 30, 54] : [6, 26];
    var ai;
    var aj;
    for (ai = 0; ai < alignCenters.length; ai += 1) {
      for (aj = 0; aj < alignCenters.length; aj += 1) {
        var ar = alignCenters[ai];
        var ac = alignCenters[aj];
        if ((ar < 9 && ac < 9) || (ar < 9 && ac > size - 10) || (ar > size - 10 && ac < 9)) continue;
        drawAlignment(ar, ac);
      }
    }

    for (i = 8; i < size - 8; i += 1) {
      if (!reserved[6][i]) setMod(6, i, i % 2 === 0);
      if (!reserved[i][6]) setMod(i, 6, i % 2 === 0);
    }
    setMod(size - 8, 8, true);

    if (version >= 7) {
      var vBits = versionInfoBits(version);
      for (i = 0; i < 18; i += 1) {
        var vDark = ((vBits >> i) & 1) === 1;
        var vr = Math.floor(i / 3);
        var vc = size - 11 + (i % 3);
        setMod(vr, vc, vDark);
        setMod(vc, vr, vDark);
      }
    }

    /* Format info cells (ECC L + mask 0 => 0x77c4) */
    var fmtBits = 0x77c4;
    for (i = 0; i < 6; i += 1) setMod(8, i, ((fmtBits >> (14 - i)) & 1) === 1);
    setMod(8, 7, ((fmtBits >> 8) & 1) === 1);
    setMod(8, 8, ((fmtBits >> 7) & 1) === 1);
    setMod(7, 8, ((fmtBits >> 6) & 1) === 1);
    for (i = 0; i < 6; i += 1) setMod(5 - i, 8, ((fmtBits >> (5 - i)) & 1) === 1);
    for (i = 0; i < 8; i += 1) setMod(8, size - 1 - i, ((fmtBits >> i) & 1) === 1);
    for (i = 0; i < 7; i += 1) setMod(size - 7 + i, 8, ((fmtBits >> (14 - i)) & 1) === 1);

    /* Place data bits in upward/downward zigzag with mask 0 ((r + c) % 2 === 0) */
    var bitIdx = 0;
    var totalBits = codewords.length * 8;
    var upward = true;
    for (c = size - 1; c > 0; c -= 2) {
      if (c === 6) c -= 1;
      for (i = 0; i < size; i += 1) {
        var row = upward ? (size - 1 - i) : i;
        var colOffset;
        for (colOffset = 0; colOffset < 2; colOffset += 1) {
          var col = c - colOffset;
          if (!reserved[row][col]) {
            var bit = 0;
            if (bitIdx < totalBits) {
              bit = (codewords[bitIdx >> 3] >> (7 - (bitIdx & 7))) & 1;
              bitIdx += 1;
            }
            grid[row][col] = ((row + col) % 2 === 0) ? (bit ^ 1) : bit;
          }
        }
      }
      upward = !upward;
    }

    return { size: size, grid: grid };
  }

  function renderQrSvg(text, pxSize) {
    var qr = encodeQr(text);
    var size = qr.size;
    var quiet = 2;
    var view = size + quiet * 2;
    var px = pxSize || 148;
    var rects = '';
    var r;
    var c;
    for (r = 0; r < size; r += 1) {
      for (c = 0; c < size; c += 1) {
        if (qr.grid[r][c]) {
          rects += 'M' + (c + quiet) + ',' + (r + quiet) + 'h1v1h-1z';
        }
      }
    }
    return (
      '<svg class="flx-qr-svg" width="' + px + '" height="' + px + '" viewBox="0 0 ' + view + ' ' + view + '" ' +
      'role="img" aria-label="QR" shape-rendering="crispEdges">' +
      '<rect width="' + view + '" height="' + view + '" fill="#FFFFFF" />' +
      '<path d="' + rects + '" fill="#111316" />' +
      '</svg>'
    );
  }

  root.FlxRouterQr = { renderQrSvg: renderQrSvg };
})(window);
