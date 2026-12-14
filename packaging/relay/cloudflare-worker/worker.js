// SPDX-License-Identifier: Apache-2.0
// flx Zero-Storage Ciphertext Relay for Cloudflare Workers + Durable Objects.
// Zero npm deps, zero KV/D1/R2 persistence, header-only double-hashed verifier auth,
// bounded peer/session/byte budgets, per-sender FLXC group auth, and BigInt 64-bit seqs.

const MAX_FRAME_BYTES = 65536, MAX_ACTIVE_PEERS = 1024, MAX_SESSIONS = 2048;
const MAX_RESUME_FRAMES = 64, MAX_RESUME_BYTES = 262144, MAX_GLOBAL_RESUME_BYTES = 4194304;
const MAX_SENDER_FRAMES = 16, MAX_SENDER_BYTES = 65536, MAX_U64 = (1n << 64n) - 1n;
const HEX64_RE = /^[0-9a-f]{64}$/, ROOM_RE = /^[a-zA-Z0-9_-]{1,64}$/, U64_DEC_RE = /^\d{1,20}$/;
const MAGIC_PING = 0x464c5850, MAGIC_PONG = 0x464c5851, MAGIC_CTRL = 0x464c5843, MAGIC_ACK = 0x464c5841;
const ENC = new TextEncoder();

function bytesToHex(u8) {
  let out = "";
  for (let i = 0; i < u8.length; i += 1) out += u8[i].toString(16).padStart(2, "0");
  return out;
}

function hexToBytes(hex) {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i += 1) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

async function domainHashHex(prefix, rawBytes) {
  const p = ENC.encode(prefix);
  const buf = new Uint8Array(p.length + rawBytes.length);
  buf.set(p, 0);
  buf.set(rawBytes, p.length);
  return bytesToHex(new Uint8Array(await crypto.subtle.digest("SHA-256", buf)));
}

function readU32BE(u8, off) {
  return (((u8[off] << 24) >>> 0) + (u8[off + 1] << 16) + (u8[off + 2] << 8) + u8[off + 3]);
}

function readU64BE(u8, off) {
  return (BigInt(readU32BE(u8, off)) << 32n) | BigInt(readU32BE(u8, off + 4));
}

function safeSend(ws, data) {
  try { ws.send(data); return true; } catch (_) { return false; }
}

export class RelayRoom {
  constructor(state, env) {
    this.state = state;
    this.env = env;
    this.active = new Map();
    this.sessions = new Map();
    this.globalCachedBytes = 0;
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname === "/healthz") {
      return Response.json({
        ok: true, mode: "zero-storage-ciphertext-relay",
        persisted_messages: 0, active_peers: this.active.size, cached_resume_bytes: this.globalCachedBytes,
      });
    }
    if ((request.headers.get("Upgrade") || "").toLowerCase() !== "websocket") {
      return new Response("Upgrade: websocket required", { status: 426 });
    }
    if (url.searchParams.has("token") || url.searchParams.has("token_hash") || url.searchParams.has("wire_auth")) {
      return new Response("credentials forbidden in URL query; use X-Flx-Wire-Auth header", { status: 400 });
    }
    const wireAuthHex = (request.headers.get("X-Flx-Wire-Auth") || "").toLowerCase();
    if (!HEX64_RE.test(wireAuthHex)) return new Response("invalid X-Flx-Wire-Auth header", { status: 401 });
    const grpAuthHex = (request.headers.get("X-Flx-Group-Auth") || wireAuthHex).toLowerCase();
    if (!HEX64_RE.test(grpAuthHex)) return new Response("invalid X-Flx-Group-Auth header", { status: 401 });

    const ackRaw = request.headers.get("X-Flx-Last-Acked-Seq") || url.searchParams.get("last_acked_seq") || "0";
    if (!U64_DEC_RE.test(ackRaw)) return new Response("invalid last_acked_seq", { status: 400 });
    const ackFloor = BigInt(ackRaw);
    if (ackFloor > MAX_U64) return new Response("last_acked_seq overflow", { status: 400 });

    const verifier = await domainHashHex("flx-relay-verifier:", hexToBytes(wireAuthHex));
    const groupVerifier = await domainHashHex("flx-relay-group-verifier:", hexToBytes(grpAuthHex));
    const tagHex = verifier.slice(0, 16);

    const existing = this.sessions.get(tagHex);
    if (existing) {
      if (existing.verifier !== verifier || existing.groupVerifier !== groupVerifier) {
        return new Response("authentication mismatch", { status: 403 });
      }
    } else if (this.sessions.size >= MAX_SESSIONS) {
      return new Response("session capacity reached", { status: 503 });
    }
    if (!this.active.has(tagHex) && this.active.size >= MAX_ACTIVE_PEERS) {
      return new Response("active peer capacity reached", { status: 503 });
    }

    const pair = new WebSocketPair();
    pair[1].accept();
    this.attachPeer(tagHex, verifier, groupVerifier, ackFloor, pair[1]);
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  trimAck(sess, ackSeq) {
    if (ackSeq > sess.ackedSeq) sess.ackedSeq = ackSeq;
    const before = sess.bytes;
    sess.cache = sess.cache.filter((item) => item.seq > sess.ackedSeq);
    sess.bytes = sess.cache.reduce((sum, item) => sum + item.frame.byteLength, 0);
    this.globalCachedBytes = Math.max(0, this.globalCachedBytes - (before - sess.bytes));
  }

  attachPeer(tagHex, verifier, groupVerifier, ackFloor, ws) {
    let sess = this.sessions.get(tagHex);
    if (!sess) {
      sess = { verifier, groupVerifier, ackedSeq: ackFloor, cache: [], bytes: 0, timer: null };
      this.sessions.set(tagHex, sess);
    } else {
      if (sess.timer) { clearTimeout(sess.timer); sess.timer = null; }
      this.trimAck(sess, ackFloor);
    }
    const prev = this.active.get(tagHex);
    if (prev && prev.ws !== ws) { try { prev.ws.close(1000, "superseded"); } catch (_) {} }
    this.active.set(tagHex, { ws, groupVerifier });
    for (const item of sess.cache) { if (!safeSend(ws, item.frame)) break; }

    ws.addEventListener("message", (ev) => {
      const cur = this.active.get(tagHex);
      if (!cur || cur.ws !== ws || typeof ev.data === "string") return;
      this.onFrame(tagHex, groupVerifier, ws, new Uint8Array(ev.data));
    });
    const onLeave = () => {
      const cur = this.active.get(tagHex);
      if (!cur || cur.ws !== ws) return;
      this.active.delete(tagHex);
      const graceMs = Number((this.env && this.env.RESUME_GRACE_MS) || "30000");
      sess.timer = setTimeout(() => {
        if (!this.active.has(tagHex)) {
          this.globalCachedBytes = Math.max(0, this.globalCachedBytes - sess.bytes);
          this.sessions.delete(tagHex);
        }
      }, graceMs);
    };
    ws.addEventListener("close", onLeave);
    ws.addEventListener("error", onLeave);
  }

  onFrame(srcTagHex, srcGroupVerifier, srcWs, frame) {
    if (frame.byteLength < 12 || frame.byteLength > MAX_FRAME_BYTES) return;
    const magic = readU32BE(frame, 0);
    if (frame.byteLength === 20 && magic === MAGIC_PING) {
      const pong = new Uint8Array(frame);
      pong.set([0x46, 0x4c, 0x58, 0x51], 0);
      safeSend(srcWs, pong);
      return;
    }
    if (frame.byteLength === 12 && magic === MAGIC_ACK) {
      const sess = this.sessions.get(srcTagHex);
      if (sess) this.trimAck(sess, readU64BE(frame, 4));
      return;
    }
    if (frame.byteLength >= 20 && magic === MAGIC_CTRL) {
      const dstTagHex = bytesToHex(frame.subarray(4, 12));
      const dstSess = this.sessions.get(dstTagHex);
      if (!dstSess || dstSess.groupVerifier !== srcGroupVerifier) return;
      const ctrlSeq = readU64BE(frame, 12), len = frame.byteLength;
      if (ctrlSeq > dstSess.ackedSeq && dstSess.cache.length < MAX_RESUME_FRAMES &&
          dstSess.bytes + len <= MAX_RESUME_BYTES && this.globalCachedBytes + len <= MAX_GLOBAL_RESUME_BYTES) {
        let sCount = 0, sBytes = 0;
        for (const it of dstSess.cache) if (it.src === srcTagHex) { sCount += 1; sBytes += it.frame.byteLength; }
        if (sCount < MAX_SENDER_FRAMES && sBytes + len <= MAX_SENDER_BYTES) {
          dstSess.cache.push({ src: srcTagHex, seq: ctrlSeq, frame: frame.slice() });
          dstSess.bytes += len;
          this.globalCachedBytes += len;
        }
      }
      const dst = this.active.get(dstTagHex);
      if (dst) safeSend(dst.ws, frame);
      return;
    }
    if (frame.byteLength >= 28) {
      const dst = this.active.get(bytesToHex(frame.subarray(0, 8)));
      if (dst) safeSend(dst.ws, frame);
    }
  }
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const room = url.searchParams.get("room") || "default";
    if (!ROOM_RE.test(room)) return new Response("invalid room name", { status: 400 });
    return env.RELAY_ROOM.get(env.RELAY_ROOM.idFromName(room)).fetch(request);
  },
};
