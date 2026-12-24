// SPDX-License-Identifier: AGPL-3.0-or-later
// The screen "Sikkatu" (PR 6.9). Operit finds a screen by its file, so it has one of its own.
'use strict';

Object.defineProperty(exports, '__esModule', { value: true });
const screens = require('./screens.js');

exports.default = function Screen(ctx) {
  return screens.beside(ctx);
};
