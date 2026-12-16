/*
 * flx Browser Extension — Unified 1.5px Monochrome Linear SVG Icons
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var BRAND_MARK =
    '<rect x="16" y="16" width="480" height="480" rx="108" fill="var(--brand-sq-fill)" stroke="var(--brand-sq-stroke)" stroke-width="14" />' +
    '<g class="flx-whole">' +
      '<path class="flx-dorsalfin" fill="var(--brand-mark-secondary)" fill-rule="evenodd" d="M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z" />' +
      '<path fill="var(--brand-mark-primary)" fill-rule="evenodd" d="M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248C364 251 376 252 387 251C398 250 407 245 417 242Z" />' +
      '<path class="flx-crest" fill="var(--brand-mark-primary)" fill-rule="evenodd" d="M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z" />' +
    '</g>';

  var PATHS = {
    brand: BRAND_MARK,
    power:
      '<path d="M12 3v8" />' +
      '<path d="M6.8 6.4a7.5 7.5 0 1 0 10.4 0" />',
    globe:
      '<circle cx="12" cy="12" r="8.5" />' +
      '<path d="M3.8 12h16.4" />' +
      '<path d="M12 3.5c2.4 2.5 3.6 5.3 3.6 8.5s-1.2 6-3.6 8.5c-2.4-2.5-3.6-5.3-3.6-8.5s1.2-6 3.6-8.5z" />',
    languages:
      '<path d="M4 6h9M8.5 4v2M11 6c-.8 3.6-3.1 6.7-6.5 8.5M6.5 9.5c1.3 1.7 3.1 3.2 5 4.2" />' +
      '<path d="M13 19l3.2-8.5L19.5 19M14.2 16.2h4.1" />',
    sun:
      '<circle cx="12" cy="12" r="4" />' +
      '<path d="M12 3v2M12 19v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M3 12h2M19 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />',
    moon:
      '<path d="M19 14.2A7.5 7.5 0 0 1 9.8 5a7.5 7.5 0 1 0 9.2 9.2z" />',
    monitor:
      '<rect x="3.5" y="4.5" width="17" height="11.5" rx="2" />' +
      '<path d="M9 19.5h6M12 16v3.5" />',
    chevronDown:
      '<path d="M6.5 9.5l5.5 5 5.5-5" />',
    check:
      '<path d="M5.5 12.5l4.2 4.2L18.5 7.5" />',
    search:
      '<circle cx="10.8" cy="10.8" r="6.3" />' +
      '<path d="M15.6 15.6L20 20" />',
    close:
      '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />',
    cpu:
      '<rect x="7" y="7" width="10" height="10" rx="2" />' +
      '<path d="M9.5 3.5v3.5M14.5 3.5v3.5M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5" />',
    route:
      '<circle cx="5.5" cy="6.5" r="2" />' +
      '<circle cx="18.5" cy="17.5" r="2" />' +
      '<path d="M7.5 6.5h4.5a3 3 0 0 1 3 3v5a3 3 0 0 0 1.5 2.6" />',
    layers:
      '<path d="M12 4L3.5 8.5 12 13l8.5-4.5L12 4z" />' +
      '<path d="M3.5 12.5L12 17l8.5-4.5" />' +
      '<path d="M3.5 16.5L12 21l8.5-4.5" />',
    sliders:
      '<path d="M4 7h16M4 17h16" />' +
      '<circle cx="9" cy="7" r="2" />' +
      '<circle cx="15" cy="17" r="2" />',
    refresh:
      '<path d="M19 7v4.5h-4.5" />' +
      '<path d="M18.6 11.5a7.2 7.2 0 1 0-1.6 6" />',
    heal:
      '<path d="M12 3.5l7 3v5.2c0 4.2-2.9 7.8-7 8.8-4.1-1-7-4.6-7-8.8V6.5l7-3z" />' +
      '<path d="M9.2 12.2l2 2 3.8-4" />',
    mesh:
      '<circle cx="6" cy="6" r="2.2" />' +
      '<circle cx="18" cy="6" r="2.2" />' +
      '<circle cx="12" cy="18" r="2.2" />' +
      '<path d="M8.2 6h7.6M7.1 7.9l3.8 8.2M16.9 7.9l-3.8 8.2" />',
    qr:
      '<rect x="4" y="4" width="6" height="6" rx="1" />' +
      '<rect x="14" y="4" width="6" height="6" rx="1" />' +
      '<rect x="4" y="14" width="6" height="6" rx="1" />' +
      '<path d="M14 14h2.5v2.5H14zM18 14h2M14 19h6M18 17v3" />',
    copy:
      '<rect x="9" y="9" width="11" height="11" rx="2" />' +
      '<path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1" />'
  };

  function svgMarkup(name, size) {
    var px = size || 16;
    if (name === 'brand') {
      return (
        '<svg class="flx-icon" width="' + px + '" height="' + px + '" viewBox="0 0 512 512" ' +
        'fill="none" aria-hidden="true">' + BRAND_MARK + '</svg>'
      );
    }
    var body = PATHS[name] || PATHS.globe;
    return (
      '<svg class="flx-icon" width="' + px + '" height="' + px + '" viewBox="0 0 24 24" ' +
      'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" ' +
      'aria-hidden="true">' + body + '</svg>'
    );
  }

  var api = {
    svgMarkup: svgMarkup,
    names: Object.keys(PATHS)
  };

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = api;
  }
  root.FlxExtIcons = api;
})(typeof window !== 'undefined' ? window : globalThis);
