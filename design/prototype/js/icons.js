/*
 * flx Unified 1.5px Monochrome Linear SVG Icon System
 * Strict ES2017. Zero emojis. Desktop sizes: 16 / 18 / 20px; TV sizes: 28 / 32 / 36px.
 */
(function (global) {
  'use strict';

  var PATHS = {
    brand:
      '<path d="M5 17L12 5l7 12" />' +
      '<path d="M8.5 14h7" />',
    shield:
      '<path d="M12 3l7 3v5c0 4.5-3 8.2-7 9.8C8 19.2 5 15.5 5 11V6l7-3z" />' +
      '<path d="M9.2 12.2l1.9 1.9 3.8-4" />',
    power:
      '<path d="M12 3v8" />' +
      '<path d="M6.8 6.4a7.5 7.5 0 1 0 10.4 0" />',
    globe:
      '<circle cx="12" cy="12" r="8.5" />' +
      '<path d="M3.8 12h16.4" />' +
      '<path d="M12 3.5c2.4 2.5 3.6 5.3 3.6 8.5s-1.2 6-3.6 8.5c-2.4-2.5-3.6-5.3-3.6-8.5s1.2-6 3.6-8.5z" />',
    route:
      '<circle cx="5.5" cy="6.5" r="2" />' +
      '<circle cx="18.5" cy="17.5" r="2" />' +
      '<path d="M7.5 6.5h4.5a3 3 0 0 1 3 3v5a3 3 0 0 0 1.5 2.6" />',
    cpu:
      '<rect x="7" y="7" width="10" height="10" rx="2" />' +
      '<path d="M9.5 3.5v3.5M14.5 3.5v3.5M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5" />',
    sliders:
      '<path d="M4 7h16M4 17h16" />' +
      '<circle cx="9" cy="7" r="2" />' +
      '<circle cx="15" cy="17" r="2" />',
    panelRight:
      '<rect x="3.5" y="4.5" width="17" height="15" rx="2.5" />' +
      '<path d="M14.5 4.5v15" />',
    chevronDown:
      '<path d="M6.5 9.5l5.5 5 5.5-5" />',
    chevronRight:
      '<path d="M9.5 6.5l5 5.5-5 5.5" />',
    check:
      '<path d="M5.5 12.5l4.2 4.2L18.5 7.5" />',
    search:
      '<circle cx="10.8" cy="10.8" r="6.3" />' +
      '<path d="M15.6 15.6L20 20" />',
    sun:
      '<circle cx="12" cy="12" r="4" />' +
      '<path d="M12 3v2M12 19v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M3 12h2M19 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />',
    moon:
      '<path d="M19 14.2A7.5 7.5 0 0 1 9.8 5a7.5 7.5 0 1 0 9.2 9.2z" />',
    monitor:
      '<rect x="3.5" y="4.5" width="17" height="11.5" rx="2" />' +
      '<path d="M9 19.5h6M12 16v3.5" />',
    undo:
      '<path d="M9 7H4.5v4.5" />' +
      '<path d="M4.8 11.2a7.2 7.2 0 1 1 1.5 6.3" />',
    close:
      '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />',
    activity:
      '<path d="M3.5 12h4l2.2-5 4.2 10 2.4-5h4.2" />',
    languages:
      '<path d="M4 6h9M8.5 4v2M11 6c-.8 3.6-3.1 6.7-6.5 8.5M6.5 9.5c1.3 1.7 3.1 3.2 5 4.2" />' +
      '<path d="M13 19l3.2-8.5L19.5 19M14.2 16.2h4.1" />',
    lock:
      '<rect x="5" y="10.5" width="14" height="9.5" rx="2" />' +
      '<path d="M8.5 10.5V7.8a3.5 3.5 0 0 1 7 0v2.7" />',
    contrast:
      '<circle cx="12" cy="12" r="8.5" />' +
      '<path d="M12 3.5v17" />' +
      '<path d="M12 7.5l4.2 4.2M12 12l4.2 4.2" />'
  };

  function svgMarkup(name, size) {
    var px = size || 18;
    var body = PATHS[name] || PATHS.globe;
    return (
      '<svg class="flx-icon" width="' + px + '" height="' + px + '" viewBox="0 0 24 24" ' +
      'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" ' +
      'aria-hidden="true">' + body + '</svg>'
    );
  }

  function createIcon(name, size) {
    var span = document.createElement('span');
    span.className = 'flx-icon-wrap';
    span.setAttribute('aria-hidden', 'true');
    span.innerHTML = svgMarkup(name, size);
    return span.firstChild;
  }

  global.FlxIcons = {
    svgMarkup: svgMarkup,
    createIcon: createIcon,
    names: Object.keys(PATHS)
  };
})(window);
