// SPDX-License-Identifier: AGPL-3.0-or-later
// The house in an answer of the model (PR 6.9), in a file of its own as every screen.
'use strict';

Object.defineProperty(exports, '__esModule', { value: true });
const screens = require('./screens.js');

exports.default = function Card(ctx) {
  return screens.inside(ctx);
};
