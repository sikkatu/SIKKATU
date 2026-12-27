// SPDX-License-Identifier: AGPL-3.0-or-later
// What the package brings to Operit besides its tools (PR 6.9): the screen "Sikkatu" in the
// menu, and the tag of a house in an answer, `<sikkatu project="NAME"></sikkatu>`, with
// `look="used"` for the house in three dimensions (PR 6.10), or `look="R-03"` for a sheet of its
// drawings.
'use strict';

Object.defineProperty(exports, '__esModule', { value: true });
exports.registerToolPkg = registerToolPkg;
exports.onHouse = onHouse;

/** The screen of a file; while Operit only registers them, it gives a stand-in for the file. */
const screen = (file) => (file && file.__esModule ? file.default : file);

const house = screen(require('./house.ui.js'));
const card = screen(require('./card.ui.js'));

const ROUTE = 'toolpkg:sikkatu_house:ui:house';
const TITLE = { default: 'Sikkatu' };

/** Draws the tag of a house; until its project is read whole, it is not ours. */
function onHouse(event) {
  const text = String((event && event.eventPayload && event.eventPayload.xmlContent) || '');
  const found = /<sikkatu\s+project="([^"]+)"(?:\s+look="([\w-]*)")?\s*>/.exec(text);
  if (!found) return { handled: false };
  const plain = { '&quot;': '"', '&lt;': '<', '&gt;': '>', '&amp;': '&' };
  const project = found[1].replace(/&(quot|lt|gt|amp);/g, (sign) => plain[sign]);
  const state = { project, look: found[2] || '' };
  return { handled: true, composeDsl: { screen: card, state, memo: {} } };
}

function registerToolPkg() {
  ToolPkg.registerUiRoute({
    id: 'house',
    route: ROUTE,
    runtime: 'compose_dsl',
    screen: house,
    params: {},
    // A screen that Operit keeps has its scripts from the plugin it was opened with, and those
    // end when that plugin is switched off or another is put in its place: it would stand there
    // and hear nothing, as often as it is opened. One that is opened anew has them anew, and
    // loses nothing: the house is with the server, the conversation with Operit, and an answer
    // of the model goes on without it.
    keepAlive: false,
    title: TITLE,
  });
  ToolPkg.registerNavigationEntry({
    id: 'house_menu',
    route: ROUTE,
    surface: 'main_sidebar_plugins',
    title: TITLE,
    icon: 'Home',
    order: 100,
  });
  ToolPkg.registerXmlRenderPlugin({ id: 'house_tag', tag: 'sikkatu', function: onHouse });
  return true;
}
