/*
 * flx Browser Extension — Unified 1.5px Monochrome Linear SVG Icons
 * Strict ES2017: zero nullish coalescing and zero optional chaining.
 */
(function (root) {
  'use strict';

  var PATHS = {
    brand:
      '<path d="M5 17L12 5l7 12" />' +
      '<path d="M8.5 14h7" />',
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
