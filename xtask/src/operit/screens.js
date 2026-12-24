// SPDX-License-Identifier: AGPL-3.0-or-later
// The screens of the package (PR 6.9): the conversation with the house beside it, and a card
// with the house in an answer of the model. Both show the page of the server
// (`sikkatu-api/src/view.rs`), and do for it what a page cannot: say something into the
// conversation, save, open and share a file, start the server again.
'use strict';

const kit = require('./kit.js');

/** The route of the screen, as `main.js` registers it. */
const ROUTE = 'toolpkg:sikkatu_house:ui:house';

/** How long the model may answer to what was said, ms: when it is over Operit stops it. */
const ANSWER = 3 * 60 * 60 * 1000;

/** How long the page is kept waiting for a server that starts, ms: it asks again then. */
const START = 15 * 1000;

/** The key that is on its way. */
let coming = null;

/**
 * What the page may ask for (`SikkatuHost` in it). It waits for the answer, 20 s at most, so
 * nothing here waits for the model. `more` are the ways of one screen.
 */
function host(ctx, more) {
  // Operit gives the arguments of a call as one list.
  const from = (given) => (Array.isArray(given[0]) ? given[0] : given);
  const file = (then) => async (...given) => {
    const [project, path] = from(given);
    const kept = await kit.keep(String(project), String(path || ''));
    if (then) await then(kept[0]);
    return { told: then ? '' : kept.map((p) => kit.say('saved', { path: p })).join('\n') };
  };
  return {
    say(...given) {
      const [text] = from(given);
      const sent = Tools.Chat.sendMessage(String(text), undefined, undefined, undefined, {
        runtime: 'main',
        timeout_ms: ANSWER,
      });
      // It resolves once the model has answered; the page has long been told it went.
      Promise.resolve(sent).catch((e) => ctx.showToast(kit.say('not_sent', { why: kit.why(e) })));
      return {};
    },
    open: file((path) => Tools.Files.open(path)),
    share: file((path) => Tools.Files.share(path)),
    save: file(null),
    async renew() {
      if (!coming) {
        kit.forget();
        coming = kit.pageKey().finally(() => {
          coming = null;
        });
      }
      const later = new Promise((done) => setTimeout(() => done(''), START));
      return { key: await Promise.race([coming, later]) };
    },
    ...more,
  };
}

/** The page of the server; until it is there, what is going on, or what is in the way. */
function page(ctx, { name, asks, more }) {
  const { UI } = ctx;
  const colors = ctx.MaterialTheme.colorScheme;
  const [url, setUrl] = ctx.useState('url', '');
  const [doing, setDoing] = ctx.useState('doing', '');
  const [trouble, setTrouble] = ctx.useState('trouble', '');
  const [begun, setBegun] = ctx.useState('begun', false);

  const begin = async () => {
    setBegun(true);
    setTrouble('');
    setDoing(kit.say('starting'));
    try {
      const key = await kit.pageKey(setDoing);
      const said = { k: key, l: kit.lang(), ...asks };
      const query = Object.keys(said).map((k) => `${k}=${encodeURIComponent(said[k])}`);
      // What stands after `#` is sent nowhere.
      setUrl(`${kit.address()}/view#${query.join('&')}`);
    } catch (e) {
      setTrouble(kit.why(e));
    }
    setDoing('');
  };

  if (url) {
    const controller = ctx.createWebViewController(name);
    controller.addJavascriptInterface('SikkatuHost', host(ctx, more));
    return UI.WebView({
      key: name,
      fillMaxSize: true,
      url,
      controller,
      javaScriptEnabled: true,
      domStorageEnabled: true,
      allowFileAccess: false,
      allowFileAccessFromFileURLs: false,
      allowUniversalAccessFromFileURLs: false,
      supportMultipleWindows: false,
      supportZoom: false,
      // The server was gone before the page came: afterwards the page looks to it itself.
      onReceivedError: (event) => {
        kit.forget();
        setUrl('');
        setTrouble(kit.say('no_answer', { why: String(event.description || event.errorCode) }));
      },
    });
  }
  const words = UI.Text({
    text: trouble || doing || kit.say('starting'),
    style: 'bodyMedium',
    color: trouble ? colors.error : colors.onSurfaceVariant,
  });
  const below = trouble
    ? UI.Button({ text: kit.say('again'), onClick: begin })
    : UI.CircularProgressIndicator({});
  return UI.Column(
    {
      fillMaxSize: true,
      padding: 24,
      spacing: 16,
      horizontalAlignment: 'center',
      verticalArrangement: 'center',
      onLoad: async () => {
        if (!begun) await begin();
      },
    },
    [words, below],
  );
}

/** The conversation, and the house beside it; on a narrow screen the house is over it. */
function beside(ctx) {
  const { UI } = ctx;
  const [open, setOpen] = ctx.useState('open', true);
  const close = () => {
    setOpen(false);
    return {};
  };
  const chat = UI.AiChat({ fillMaxSize: true });
  const show = UI.Button({ text: kit.say('open'), onClick: () => setOpen(true) });
  const content = UI.Box(
    { fillMaxSize: true, contentAlignment: 'centerEnd' },
    open ? [chat] : [chat, show],
  );
  return UI.AdaptiveSidePanel(
    {
      fillMaxSize: true,
      open,
      side: page(ctx, { name: 'sikkatu_house', asks: {}, more: { close } }),
      onOpenChanged: (now) => setOpen(now === true),
      defaultWidth: 480,
      minWidth: 320,
      minContentWidth: 320,
      breakpoint: 600,
    },
    content,
  );
}

/** The house in an answer of the model: its project is in the tag. */
function inside(ctx) {
  const { UI } = ctx;
  const [project] = ctx.useState('project', '');
  const show = () => {
    ctx.navigate(ROUTE);
    return {};
  };
  const house = page(ctx, {
    name: `sikkatu_card_${project}`,
    asks: { p: project, c: 1 },
    more: { show },
  });
  return UI.Box({ fillMaxWidth: true, height: 430 }, house);
}

module.exports = { beside, inside };
