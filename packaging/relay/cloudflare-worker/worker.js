// SPDX-License-Identifier: Apache-2.0
// flx Zero-Storage Ciphertext Relay for Cloudflare Workers + Durable Objects.
// Zero external npm dependencies (ES2017/Workers standard).
// Zero message persistence: NEVER writes payloads to KV, D1, R2, or DO storage.
// Stores ONLY 64-hex SHA-256 token_hash in RAM; never accepts plaintext tokens.

const MAX_FRAME_BYTES = 65536;
const MAX_RESUME_CACHE = 64;
const TOKEN_HASH_RE = /^[0-9a-f]{64}$/;
const MAGIC_PING = 0x464c5850; // "FLXP"
const MAGIC_PONG = 0x464c5851; // "FLXQ"
const MAGIC_CTRL = 0x464c5843; // "FLXC"
const MAGIC_ACK = 0x464c5841;  // "FLXA"

function bytesToHex(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) out += bytes[i].toString(16).padStart(2, "0");
  return out;
}

function readU32BE(u8, off) {
  return (((u8[off] << 24) >>> 0) + (u8[off + 1] << 16) + (u8[off + 2] << 8) + u8[off + 3]);
}

function readU64BE(u8, off) {
  return readU32BE(u8, off) * 4294967296 + readU32BE(u8, off + 4);
}

function safeSend(ws, data) {
  try {
    ws.send(data);
    return true;
  } catch (_) {
    return false;
  }
}

export class RelayRoom {
  constructor(state, env) {
    this.state = state;
    this.env = env;
    this.active = new Map();   // tagHex -> { ws, tokenHash }
    this.sessions = new Map(); // tagHex -> { tokenHash, ackedSeq, cache, timer }
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname === "/healthz") {
      return Response.json({
        ok: true,
        mode: "zero-storage-ciphertext-relay",
        persisted_messages: 0,
        active_peers: this.active.size,
      });
    }
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("Upgrade: websocket required", { status: 426 });
    }
    const tokenHash = (
      request.headers.get("X-Flx-Token-Hash") || url.searchParams.get("token_hash") || ""
    ).toLowerCase();
    if (!TOKEN_HASH_RE.test(tokenHash)) {
      return new Response("invalid SHA-256 token_hash", { status: 401 });
    }
    const rawAck = Number(url.searchParams.get("last_acked_seq") || "0");
    const ackFloor = Number.isSafeInteger(rawAck) && rawAck >= 0 ? rawAck : 0;
    const tagHex = tokenHash.slice(0, 16);
    const existing = this.sessions.get(tagHex);
    if (existing && existing.tokenHash !== tokenHash) {
      return new Response("routing tag conflict", { status: 403 });
    }

    const pair = new WebSocketPair();
    pair[1].accept();
    this.attachPeer(tagHex, tokenHash, ackFloor, pair[1]);
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  attachPeer(tagHex, tokenHash, ackFloor, ws) {
    let sess = this.sessions.get(tagHex);
    if (!sess) {
      sess = { tokenHash, ackedSeq: ackFloor, cache: [], timer: null };
      this.sessions.set(tagHex, sess);
    } else {
      if (sess.timer) {
        clearTimeout(sess.timer);
        sess.timer = null;
      }
      if (ackFloor > sess.ackedSeq) sess.ackedSeq = ackFloor;
      sess.cache = sess.cache.filter((item) => item.seq > sess.ackedSeq);
    }

    const prev = this.active.get(tagHex);
    if (prev && prev.ws !== ws) {
      try { prev.ws.close(1000, "superseded"); } catch (_) {}
    }
    this.active.set(tagHex, { ws, tokenHash });
    for (const item of sess.cache) {
      if (!safeSend(ws, item.frame)) break;
    }

    ws.addEventListener("message", (ev) => {
      if (typeof ev.data !== "string") this.onFrame(tagHex, ws, new Uint8Array(ev.data));
    });
    const onLeave = () => {
      const cur = this.active.get(tagHex);
      if (!cur || cur.ws !== ws) return;
      this.active.delete(tagHex);
      const graceMs = Number((this.env && this.env.RESUME_GRACE_MS) || "30000");
      sess.timer = setTimeout(() => {
        if (!this.active.has(tagHex)) this.sessions.delete(tagHex);
      }, graceMs);
    };
    ws.addEventListener("close", onLeave);
    ws.addEventListener("error", onLeave);
  }

  onFrame(srcTagHex, srcWs, frame) {
    if (frame.byteLength < 12 || frame.byteLength > MAX_FRAME_BYTES) return;
    const magic = readU32BE(frame, 0);
    if (frame.byteLength === 20 && magic === MAGIC_PING) {
      const pong = new Uint8Array(frame);
      pong[0] = (MAGIC_PONG >>> 24) & 0xff;
      pong[1] = (MAGIC_PONG >>> 16) & 0xff;
      pong[2] = (MAGIC_PONG >>> 8) & 0xff;
      pong[3] = MAGIC_PONG & 0xff;
      safeSend(srcWs, pong);
      return;
    }
    if (frame.byteLength === 12 && magic === MAGIC_ACK) {
      const ackSeq = readU64BE(frame, 4);
      const sess = this.sessions.get(srcTagHex);
      if (sess && ackSeq > sess.ackedSeq) {
        sess.ackedSeq = ackSeq;
        sess.cache = sess.cache.filter((item) => item.seq > sess.ackedSeq);
      }
      return;
    }
    if (frame.byteLength >= 20 && magic === MAGIC_CTRL) {
      const dstTagHex = bytesToHex(frame.subarray(4, 12));
      const ctrlSeq = readU64BE(frame, 12);
      const dstSess = this.sessions.get(dstTagHex);
      if (dstSess && ctrlSeq > dstSess.ackedSeq) {
        if (dstSess.cache.length >= MAX_RESUME_CACHE) dstSess.cache.shift();
        dstSess.cache.push({ seq: ctrlSeq, frame: frame.slice() });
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
    const id = env.RELAY_ROOM.idFromName(url.searchParams.get("room") || "default");
    return env.RELAY_ROOM.get(id).fetch(request);
  },
};
