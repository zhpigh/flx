// SPDX-License-Identifier: Apache-2.0

/**
 * SSOT §5 Youkun 420ms "Breakwater Glide" click & StartWindow micro-motion spec for HarmonyOS NEXT:
 * - Duration: 420ms, cubic-bezier(0.22, 1, 0.36, 1), single-shot, 1.2s throttle, 0% idle CPU.
 * - Canonical 512x512 pivots: whole (256,268) surge (+12,-8) -3.5deg scale 1.028;
 *   dorsal fin (344,214) +11deg; gill crest (356,224) +5px.
 * - Respects system reduce-motion preference (skips motion when enabled).
 */
export interface FlxYoukunMotionSpec {
  readonly durationMs: number;
  readonly throttleMs: number;
  readonly easingBezier: readonly [number, number, number, number];
  readonly wholePivot: readonly [number, number];
  readonly dorsalFinPivot: readonly [number, number];
  readonly crestPivot: readonly [number, number];
  readonly wholePeakTranslate: readonly [number, number];
  readonly wholePeakRotateDeg: number;
  readonly wholePeakScale: number;
  readonly dorsalFinPeakRotateDeg: number;
  readonly crestPeakTranslateX: number;
}

export const FLX_YOUKUN_MOTION_SPEC: FlxYoukunMotionSpec = {
  durationMs: 420,
  throttleMs: 1200,
  easingBezier: [0.22, 1.0, 0.36, 1.0],
  wholePivot: [256, 268],
  dorsalFinPivot: [344, 214],
  crestPivot: [356, 224],
  wholePeakTranslate: [12, -8],
  wholePeakRotateDeg: -3.5,
  wholePeakScale: 1.028,
  dorsalFinPeakRotateDeg: 11,
  crestPeakTranslateX: 5
};

export class FlxYoukunMotionThrottle {
  private lastTriggeredMs: number = -FLX_YOUKUN_MOTION_SPEC.throttleMs;

  canTrigger(nowMs: number, reduceMotion: boolean): boolean {
    if (reduceMotion) return false;
    if (nowMs - this.lastTriggeredMs < FLX_YOUKUN_MOTION_SPEC.throttleMs) return false;
    this.lastTriggeredMs = nowMs;
    return true;
  }
}
