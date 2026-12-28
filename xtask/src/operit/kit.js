// SPDX-License-Identifier: AGPL-3.0-or-later
// What the tools and the screens of the package of Operit share (PR 6.9): the server of
// Sikkatu in the Linux of Operit, and the calls to it.
//
// The server is started when it is needed and is not there: Operit ends it with itself. The
// package that brings the program along puts it in its place first. Everything of Sikkatu is
// in one folder of that Linux, `SIKKATU_HOME`: bin/sikkatu, token, projects/, serve.log.
//
// `cargo xtask operit-pkg` puts the object `MADE` before this file: what the package was made
// for (the tools, the words in every language, the program inside).
'use strict';

/** Where the finished files go for the user to find them. */
const DOWNLOADS = '/sdcard/Download/Sikkatu';

/** All drawings of a project in one PDF, which the server makes when it is asked for it. */
const PAPER = 'print/drawings.pdf';

/** The letters of Chinese on Android: the Linux of Operit has none, and does not see this folder. */
const LETTERS = '/system/fonts/NotoSansCJK-Regular.ttc';

/** How long one request waits for a call, and a tool for all of it, seconds. */
const AT_ONCE = 50;
const PATIENCE = 600;

/**
 * The same of a call that asks the model of the user, and when it is given nothing new to ask:
 * Operit lets a script run for half an hour.
 */
const READING = 1500;
const LAST = 240;

/** The token, and what `/health` said of the server, once they are known. */
let token = '';
let server = null;
let starting = null;

// ---------------------------------------------------------------- the words

/** What is set for the package in Operit, or what is usual. */
function setting(name, usual) {
  const given = getEnv(name);
  return (given === undefined || given === null ? '' : String(given).trim()) || usual || '';
}

let spoken = '';

/** The language of the tablet, of those the package speaks. */
function lang() {
  if (spoken) return spoken;
  let tag = '';
  try {
    // Operit itself speaks fewer languages than the tablet.
    const system = Java.type('android.content.res.Resources').getSystem();
    tag = String(system.getConfiguration().getLocales().get(0).toLanguageTag());
  } catch (_) {
    tag = String(getLang() || '');
  }
  const first = (l) => l.toLowerCase().split(/[-_]/)[0];
  const all = Object.keys(MADE.words);
  spoken = all.find((l) => l === tag) || all.find((l) => first(l) === first(tag)) || 'en';
  return spoken;
}

const filled = (text, values) =>
  text.replace(/\{(\w+)\}/g, (hole, name) => (values && name in values ? values[name] : hole));

/** The words `name` of the package in the language of the tablet. */
const say = (name, values) => filled(MADE.words[lang()][name], values);

/** Something is in the way, and the words say what. */
class Trouble extends Error {
  constructor(name, values) {
    super(say(name, values));
    this.trouble = name;
  }
}

const why = (e) => String((e && e.message) || e);

// ---------------------------------------------------------------- the server

/** The address of the server. The token goes there, so it is never one outside. */
function address() {
  const url = setting('SIKKATU_URL', 'http://127.0.0.1:8790').replace(/\/+$/, '');
  if (!/^http:\/\/(127\.0\.0\.1|localhost|\[::1\]):\d+$/.test(url)) {
    throw new Trouble('address', { url });
  }
  return url.replace('localhost', '127.0.0.1');
}

/** One request; `status` and `text` of its answer. Without any answer it throws. */
async function request(method, path, { body, headers, wait } = {}) {
  const answer = await Tools.Net.http({
    url: address() + path,
    method,
    headers: { ...(token && { Authorization: `Bearer ${token}` }), ...headers },
    ...(body !== undefined && { body }),
    connect_timeout: 5,
    read_timeout: (wait || 0) + 20,
  });
  return { status: Number(answer.statusCode), text: String(answer.content || '') };
}

const quoted = (text) => `'${String(text).replace(/'/g, `'\\''`)}'`;

/** Runs `script` in the Linux of Operit: its exit code and what it printed. */
async function shell(script, seconds) {
  let done;
  try {
    const how = { executorKey: 'sikkatu', timeoutMs: seconds * 1000 };
    done = await Tools.System.terminal.hiddenExec(script, how);
  } catch (e) {
    throw new Trouble('no_linux', { why: why(e) });
  }
  if (done.timedOut) throw new Trouble('no_linux', { why: `${seconds} s` });
  return { code: Number(done.exitCode), text: String(done.output || '').trim() };
}

/** What the program printed in place of doing it: its refusals are JSON. */
function refusal(text) {
  try {
    return JSON.parse(text.split('\n').pop()).error.message;
  } catch (_) {
    return text.slice(-500) || 'sikkatu';
  }
}

/** Puts the letters of Chinese into `folder` of the Linux, for drawings on paper. A tablet that
    has them elsewhere prints none, and the server says so. */
async function letters(folder_) {
  const to = `${folder_}/${LETTERS.split('/').pop()}`;
  const files = [Tools.Files.exists(LETTERS), Tools.Files.exists(to, 'linux')];
  const [here, there] = await Promise.all(files);
  if (!here.exists || (there.exists && there.size === here.size)) return;
  await Tools.Files.copy(LETTERS, to, false, 'android', 'linux');
}

/**
 * Starts the server and gives back its token; `tell` hears what is done meanwhile. The server
 * `other` of another version is ended first, unless a call is at work in it.
 */
async function start(tell, other) {
  tell(say('starting'));
  const home = setting('SIKKATU_HOME', '/root/.sikkatu');
  const own = setting('SIKKATU_BIN', '');
  const packed = MADE.program;
  const names = [
    `H=${quoted(home)}`,
    `B=${quoted(own || `${home}/bin/sikkatu`)}`,
    `A=${quoted(address().slice('http://'.length))}`,
    'mkdir -p "$H/bin" "$H/projects" && chmod 700 "$H" || exit 9',
  ].join('\n');
  if (packed && !own) {
    const check = `${names}\n[ -x "$B" ] && [ "$(cat "$B.sha256" 2>/dev/null)" = ${packed.sha256} ]`;
    if ((await shell(check, 30)).code !== 0) {
      tell(say('installing'));
      const file = await ToolPkg.readResource('program', `sikkatu-${packed.sha256}.gz`, true);
      // The new program takes the place of the old one whole.
      const install = [
        names,
        `N="$B.$$"; trap 'rm -f "$N"' EXIT`,
        `gzip -dc ${quoted(file)} > "$N" || exit 9`,
        `echo "${packed.sha256}  $N" | sha256sum -c - >/dev/null || exit 9`,
        'chmod 755 "$N" || exit 9',
        `mv -f "$N" "$B" && echo ${packed.sha256} > "$B.sha256" || exit 9`,
        `rm -f ${quoted(file)}`,
      ].join('\n');
      const done = await shell(install, 180);
      if (done.code !== 0) throw new Trouble('no_start', { why: refusal(done.text) });
    }
  }
  if (lang() === 'zh-CN') await letters(`${home}/fonts`).catch(() => {});
  const mode = setting('SIKKATU_LLM', '');
  const run = [
    names,
    'export SIKKATU_FONT_DIRS="$H/fonts"',
    // The server tells it back (`/health`): by it `find` knows its own.
    ...(packed && !own ? [`export SIKKATU_PACKAGE=${packed.sha256}`] : []),
    '[ -x "$B" ] || B=$(command -v sikkatu) || exit 3',
    '[ -s "$H/token" ] || "$B" token new "$H/token" || exit 9',
    ...(other ? ['"$B" serve --stop --http "$A" --token-file "$H/token" >/dev/null 2>&1'] : []),
    '"$B" serve --http "$A" --token-file "$H/token" --projects-dir "$H/projects" \\',
    `  ${mode && `--llm ${quoted(mode)} `}--detach "$H/serve.log" || exit 9`,
    'cat "$H/token"',
  ].join('\n');
  const done = await shell(run, 60);
  if (done.code === 3) throw new Trouble('no_program', { path: own || `${home}/bin/sikkatu` });
  if (done.code !== 0) throw new Trouble('no_start', { why: refusal(done.text) });
  return setting('SIKKATU_TOKEN', '') || done.text.split('\n').pop().trim();
}

/** What the server says of itself; none when nobody answers. */
async function health() {
  try {
    const answer = await request('GET', '/health');
    return answer.status === 200 ? JSON.parse(answer.text) : null;
  } catch (e) {
    if (e instanceof Trouble) throw e;
    return null;
  }
}

/** Has the server there, of the program this package was made for, and its token known. */
async function find(tell) {
  let now = await health();
  // One of another program gives way, when the package has its own with it.
  const packed = !setting('SIKKATU_BIN', '') && MADE.program;
  const other = Boolean(now && packed && now.package !== packed.sha256);
  const given = setting('SIKKATU_TOKEN', '');
  if (now && !other && (token || given)) {
    token = token || given;
  } else {
    token = await start(tell, other);
    now = await health();
  }
  if (!now) throw new Trouble('no_answer', { why: address() });
  return now;
}

/** The server, for as long as it answers. Who asks while it starts waits for the same start. */
async function ready(tell) {
  if (server) return server;
  if (!starting) {
    starting = find(tell || (() => {})).finally(() => {
      starting = null;
    });
  }
  server = await starting;
  return server;
}

/** Whether `e` says that nobody was there to hear the request. */
const unheard = (e) => /failed to connect|econnrefused|connection refused/i.test(why(e));

/**
 * The answer to a request. When none comes, the server is looked for, and started if it is
 * gone; then the request is made again, if that is `safe`: nobody has heard it, it only reads,
 * or the same server still knows it by its key.
 */
async function ask(method, path, more, safe) {
  let run = '';
  for (let tries = 0; ; tries += 1) {
    const now = await ready();
    if (run && run !== now.run && !safe) throw new Trouble('lost');
    run = now.run;
    try {
      const answer = await request(method, path, more);
      if (answer.status !== 401) return answer;
      // Another has made the token anew. A refusal at the door is no call.
      if (tries > 1) throw new Trouble('no_token', { url: address() });
      token = '';
      run = '';
    } catch (e) {
      if (e instanceof Trouble) throw e;
      if (tries > 3) throw new Trouble('no_answer', { why: why(e) });
      if (unheard(e)) run = '';
    }
    server = null;
  }
}

/** The JSON of an answer. */
function read(answer) {
  try {
    return JSON.parse(answer.text);
  } catch (_) {
    throw new Trouble('no_answer', { why: `HTTP ${answer.status}` });
  }
}

// ---------------------------------------------------------------- the model of the user

// A report of the soil in PDF is read by a language model, and nobody has told the server of one.
// The user has chosen one in Operit: the package says so with the call, puts to that model what
// the server asks, and brings back what it says. It costs what a conversation costs, and the
// pages go where the conversations go.

/**
 * So many questions are with the model at a time; fewer, once it has said that it is too much,
 * and one more again after each round without a word of that.
 */
const AT_A_TIME = 8;
let most = AT_A_TIME;
let room = AT_A_TIME;
let well = 0;

/** Questions go out so far from one another, ms: some providers count them by the second. */
const APART = 1200;
let next = 0;

/**
 * Whether the model is asked with the depth of thinking its user has chosen. By itself a model
 * may think until its limit and say nothing, and with that depth it may think less.
 */
let chosenDepth = false;

/** A limit of an answer, tokens, that has room for what a model thinks and for what it says. */
const ENOUGH = 32000;

/** Whose model looks at pictures: the task of Operit it is chosen for. */
let looks = '';

/** After these pauses a question that has failed is put once more, seconds. */
const PAUSES = [10, 40];

/** What does not pass by itself: a wrong key, a model that is not there, a question too long. */
const LASTING = /\b(400|401|402|403|404|413|422)\b/;

/** The model the user has chosen for the task `task`; none when Operit does not tell. */
async function chosen(task) {
  try {
    const of = await Tools.SoftwareSettings.getFunctionModelConfig(task);
    const { selectedModel, config } = of;
    // A provider of this kind is told a limit even where the user has set none.
    const limited = config.maxTokensEnabled || /^ANTHROPIC/.test(config.apiProviderType);
    return {
      id: String(of.configId || config.id || ''),
      name: String(selectedModel || config.modelName),
      sees: config.enableDirectImageProcessing === true,
      tokens: limited ? Number(config.maxTokens) || 0 : 0,
      many: Number(config.maxConcurrentRequests) || 0,
    };
  } catch (_) {
    return null;
  }
}

/** Whether the server takes answers from the model of the user. */
const borrows = async () => MADE.lends === true && (await ready()).lends === true;

/** What the server is told of the model of the user: the end of an address. */
async function lent() {
  const own = (await borrows()) ? await chosen('CHAT') : null;
  if (!own) return '';
  const eyes = own.sees ? own : await chosen('IMAGE_RECOGNITION');
  looks = '';
  if (eyes && eyes.sees) looks = own.sees ? 'CHAT' : 'IMAGE_RECOGNITION';
  const both = looks && eyes.name !== own.name ? [own, eyes] : [own];
  const least = (of) => Math.min(...both.map((m) => m[of] || Infinity));
  most = Math.min(AT_A_TIME, least('many'));
  room = most;
  well = 0;
  chosenDepth = false;
  const told = { lends: both.map((m) => m.name).join(' + '), take: room };
  if (looks) told.sees = 1;
  if (least('tokens') < Infinity) told.tokens = least('tokens');
  const pairs = Object.entries(told).map(([name, v]) => `&${name}=${encodeURIComponent(v)}`);
  return pairs.join('');
}

/** What stands for the picture `url`, which has it in itself, in a question to the model. */
async function pictured(url) {
  const path = `${OPERIT_CLEAN_ON_EXIT_DIR}/sikkatu_${newKey()}.jpg`;
  await Tools.Files.writeBinary(path, url.slice(url.indexOf(',') + 1), 'android');
  try {
    const { content } = await Tools.Files.read({ path, direct_image: 'true' });
    if (!/^\s*<link /.test(content)) throw new Error('Operit took no picture');
    return content;
  } finally {
    Tools.Files.deleteFile(path, false, 'android').catch(() => {});
  }
}

/** What the model says to `to`, once it is the turn of a question. */
async function told(to, enableThinking) {
  const now = Date.now();
  const at = Math.max(now, next);
  next = at + APART;
  if (at > now) await Tools.System.sleep(at - now);
  const { text } = await Tools.Chat.call({ ...to, enableThinking, recordTokenUsage: true });
  return String(text || '');
}

/** What the model of the user says to the question `question` of the server. */
async function said(question) {
  const kinds = { system: 'SYSTEM', user: 'USER', assistant: 'ASSISTANT' };
  const turns = [];
  let functionType = 'CHAT';
  for (const { role, content } of question.messages) {
    const parts = typeof content === 'string' ? [{ text: content }] : content;
    const words = [];
    for (const part of parts) {
      if (part.image_url) functionType = looks || functionType;
      words.push(part.image_url ? await pictured(part.image_url.url) : part.text);
    }
    turns.push({ kind: kinds[role], content: words.join('\n') });
  }
  const to = { functionType, turns };
  for (const pause of [...PAUSES, 0]) {
    try {
      const asked = chosenDepth;
      let text = await told(to, asked);
      if (!text.trim() && !asked) {
        text = await told(to, true);
        if (text.trim()) chosenDepth = true;
      }
      well += 1;
      if (well >= room && room < most) {
        room += 1;
        well = 0;
      }
      return text;
    } catch (e) {
      if (/\b(429|529)\b|too many|rate.?limit|overload/i.test(why(e))) {
        room = Math.max(1, Math.floor(room / 2));
        well = 0;
      }
      if (!pause || LASTING.test(why(e))) throw e;
      await Tools.System.sleep(pause * 1000);
    }
  }
  return '';
}

/**
 * Raises the limit of an answer of the models that read, where it is lower than `tokens`, and
 * tells what it was: the user may want it back. `down` sets it as it is said.
 */
async function moreRoom(tokens, down) {
  const seen = new Set();
  const limits = [];
  for (const task of ['CHAT', 'IMAGE_RECOGNITION']) {
    const own = await chosen(task);
    if (!own || !own.id || seen.has(own.id)) continue;
    seen.add(own.id);
    if (!own.tokens || (own.tokens >= tokens && !down)) continue;
    const more = { max_tokens_enabled: true, max_tokens: tokens };
    await Tools.SoftwareSettings.updateModelConfig(own.id, more);
    limits.push({ model: own.name, was: own.tokens, now: tokens });
  }
  return limits;
}

/** Has the model of the user answer `question`, which the call at `path` asks. */
async function answer(path, question) {
  const body = await said(question).then(
    (text) => ({ text }),
    (e) => ({ error: why(e).slice(0, 300) }),
  );
  await ask('POST', `${path}/answers/${question.n}`, { body: JSON.stringify(body) }, true);
}

// ---------------------------------------------------------------- the calls

/**
 * Waits for the end of the call `job`, of which the server has said `now`: the answer of `/jobs`.
 * What the call asks meanwhile goes to the model of the user. Near the end nothing new does: its
 * answer is to find somebody here.
 */
async function ended(job, now) {
  const path = `/jobs/${encodeURIComponent(job)}`;
  const began = Date.now();
  const serves = await borrows();
  const busy = new Set();
  let patience = PATIENCE;
  let state = now || {};
  for (;;) {
    for (const question of state.asks || []) {
      if (busy.has(question.n)) continue;
      patience = READING;
      busy.add(question.n);
      // One that did not get there is asked again.
      const over = () => busy.delete(question.n);
      answer(path, question).then(over, over);
    }
    const left = patience - Math.round((Date.now() - began) / 1000);
    if ((state.state && state.state !== 'running') || left <= 0) return state;
    const wait = Math.min(AT_ONCE, left);
    const take = left > LAST ? room : 0;
    const taking = serves ? `&take=${take}&have=${[...busy].join(',')}` : '';
    state = read(await ask('GET', `${path}?wait=${wait}${taking}`, { wait }, true));
    // Without a state it is a refusal: there is no such call.
    if (!state.state) return state;
  }
}

/** A key by which the server knows a call that comes a second time. */
const newKey = () =>
  [Date.now(), Math.random(), Math.random()].map((n) => n.toString(36).replace('.', '')).join('-');

/** The arguments of `tool` out of `given`: Operit adds some of its own. */
function argumentsOf(tool, given) {
  const out = {};
  for (const name of MADE.tools[tool].takes) {
    const value = given[name];
    // Models write a field they mean to leave out as nothing, or as the word for it.
    if (value === undefined || value === null || value === '' || value === 'null') continue;
    out[name] = value;
  }
  return out;
}

/**
 * The answer of a tool. Of a refusal Operit gives the model the message alone, so all of it is
 * there. What the package has to add goes first: a long answer is cut at its end.
 */
function result(reply, note) {
  if (reply.ok === false) {
    // The limit is a setting of Operit, and there the package can help.
    const { data } = reply.error || {};
    const cramped = data && data.reason === 'llm-no-room';
    const all = cramped ? { note: say('no_room', { tokens: ENOUGH }), ...reply } : reply;
    return { success: false, message: JSON.stringify(all) };
  }
  return note ? { note, ...reply } : reply;
}

/** What the package says of a call that is still at work. */
function running({ asks, ...now }) {
  // One that asks the model of the user goes on only while a tool is there to ask it.
  const far = asks && now.progress;
  const note = far ? say('reading', { job: now.job, ...far }) : say('running', { job: now.job });
  return result({ ok: true, ...now }, note);
}

// ---------------------------------------------------------------- SikkatuCAD

/** SikkatuCAD, which shows the house from all sides, and where it is to be had. */
const CAD = 'com.sikkatu.sikkatucad';
const CAD_FROM = 'https://github.com/sikkatu/SikkatuCAD/releases/latest';

/** What begins another application: by itself, and beside this one where there is room. */
const NEW_TASK = 0x10000000;
const BESIDE = 0x1000;
/** A screen so wide, dp, is a tablet. */
const WIDE = 600;

/**
 * Brings SikkatuCAD to the screen as the user left it. Where it is not installed the page opens
 * on which one gets it, and `told` says so. Nothing is begun, and it throws, while Operit itself
 * is out of sight.
 */
function cad() {
  const from = Java.getActivity();
  const intent = from.getPackageManager().getLaunchIntentForPackage(CAD);
  if (intent) {
    const system = Java.type('android.content.res.Resources').getSystem();
    const wide = Number(system.getConfiguration().smallestScreenWidthDp) >= WIDE;
    intent.addFlags(wide ? NEW_TASK + BESIDE : NEW_TASK);
    from.startActivity(intent);
    return {};
  }
  const page = Java.type('android.net.Uri').parse(CAD_FROM);
  const look = Java.type('android.content.Intent').newInstance('android.intent.action.VIEW', page);
  look.addFlags(NEW_TASK);
  from.startActivity(look);
  return { told: say('no_cad') };
}

/** What the user has copied last, when it is a text. */
function copied() {
  const from = Java.getActivity();
  const clip = from.getSystemService('clipboard').getPrimaryClip();
  if (!clip || Number(clip.getItemCount()) < 1) return '';
  const text = clip.getItemAt(0).coerceToText(from);
  return typeof text === 'string' ? text : String((text && text.toString()) || '');
}

/**
 * The reply of `out_publish` once SikkatuCAD is on the screen: it opens nothing while it is out
 * of sight, and answers nothing while it is closed, so it is brought there and asked again.
 */
async function inSight(args, reply) {
  if (!args.show || !reply.ok) return reply;
  const { how: waits, ...before } = reply.result;
  const closed = (before.findings || []).some(({ data }) => data && data.reason === 'away');
  if (!waits && !closed) return reply;
  const { show, ids, storey, answers } = args;
  const asked = { show, ids, storey, answers: closed ? answers : undefined };
  try {
    const { told } = cad();
    if (told) return { ...reply, result: { ...reply.result, how: told } };
    const path = `/cad/show/${encodeURIComponent(args.project)}?wait=15`;
    const more = { body: JSON.stringify(asked), wait: 15 };
    const now = read(await ask('POST', path, more, true));
    return { ...reply, result: { ...before, ...now } };
  } catch (_) {
    // The house is there and waits in the Inbox of SikkatuCAD, as the reply says.
    return reply;
  }
}

// ---------------------------------------------------------------- the tools

/** Makes the call of `tool`. */
async function call(tool, given) {
  const { reads, shows, asks } = MADE.tools[tool];
  const args = argumentsOf(tool, given);
  const path = `/tools/${tool}?wait=${AT_ONCE}${asks ? await lent() : ''}`;
  const headers = { 'Idempotency-Key': newKey() };
  const more = { body: JSON.stringify(args), headers, wait: AT_ONCE };
  const answer = await ask('POST', path, more, reads);
  let reply = read(answer);
  if (answer.status === 202) {
    const now = await ended(reply.job, reply);
    if (now.state === 'running') return running(now);
    reply = now.reply || now;
  }
  if (tool === 'out_publish') reply = await inSight(args, reply);
  const project = String(args.project || '').replace(/&/g, '&amp;').replace(/"/g, '&quot;');
  // What an analysis has found is best seen in the house itself.
  const look = typeof shows === 'string' ? ` look="${shows}"` : '';
  const tag = `<sikkatu project="${project}"${look}></sikkatu>`;
  // What the program says of a new roof or of the heat of the house is for the user, and written
  // for him.
  const whole = reply.result || {};
  const texts = ['roof', 'told'].filter((name) => typeof whole[name] === 'string');
  const notes = [...texts.map((name) => say('as_it_is', { name })), MADE.cards && shows && say('show', { tag })];
  return result(reply, notes.filter(Boolean).join(' '));
}

/** The files of the release of `project`, by their paths. */
async function released(project) {
  const path = `/files/${encodeURIComponent(project)}/out/manifest.json`;
  const answer = await ask('GET', path, {}, true);
  const files = answer.status === 200 ? read(answer).files : [];
  if (!files.length) throw new Trouble('no_files', { project });
  return files.map((f) => String(f.path));
}

/** What a folder of Android with the files of `project` is called. */
const own = (project) => String(project).replace(/[\\/:*?"<>|]/g, '_');
const folder = (project) => `${DOWNLOADS}/${own(project)}`;

/**
 * Puts one file of `project` where the user finds it, and says where that is. Its path is that in
 * the release; a drawing may be there before it (`runs/`), and is put on paper for this (`print/`).
 */
async function kept(project, file) {
  const names = file.split('/');
  if (names.includes('..')) throw new Trouble('no_file', { path: file });
  const last = names[names.length - 1];
  let where = ['out', ...names];
  let to = file;
  if (names[0] === 'runs') [where, to] = [names, `drawings/${last}`];
  // What goes to a builder by itself says of which house it is.
  if (names[0] === 'print') [where, to] = [names, `${own(project)}-${last}`];
  await ready();
  const destination = `${folder(project)}/${to}`;
  const path = `/${['files', project, ...where].map(encodeURIComponent).join('/')}`;
  try {
    await Tools.Files.download({
      url: address() + path,
      destination,
      environment: 'android',
      headers: { Authorization: `Bearer ${token}` },
    });
  } catch (e) {
    // Operit tells the number of a refusal, the server what is in the way.
    const { status, text } = await request('GET', path).catch(() => ({}));
    throw status >= 400 ? new Error(refusal(text)) : e;
  }
  return destination;
}

/** The same with all of them. The drawings come on paper as well, where the server can do that. */
async function keep(project, path) {
  if (path) return [await kept(project, path)];
  const files = await released(project);
  const all = [];
  for (const file of files) all.push(await kept(project, file));
  const { prints } = await ready();
  if (prints && files.some((f) => f.startsWith('drawings/'))) {
    all.push(await kept(project, PAPER).catch(() => null));
  }
  return all.filter(Boolean);
}

/** Where a file of the user may be when only its name is known. */
const PLACES = [DOWNLOADS.replace(/\/[^/]+$/, ''), '/sdcard/Documents'];

/**
 * The file `given`. Of one attached to the conversation a model may know no more than the name it
 * had: then it is looked for by that among the files of the user, and else taken for the last
 * one with this ending that was attached.
 */
async function found(given) {
  const is = async (path) => {
    const there = await Tools.Files.exists(path);
    return Boolean(there && there.exists && !there.isDirectory);
  };
  const path = String(given).trim().replace(/^file:\/\//, '');
  if (path.startsWith('/') && (await is(path))) return path;
  const name = path.split('/').pop();
  // In a search these stand for something else.
  const pattern = name.replace(/[[\]{}?*]/g, '?');
  for (const place of name ? PLACES : []) {
    const how = { max_depth: '4', case_insensitive: 'true' };
    const all = await Tools.Files.find(place, pattern, how).catch(() => null);
    const [first] = (all && all.files) || [];
    if (first && (await is(first))) return first;
  }
  const ending = (/\.\w+$/.exec(name) || [''])[0].toLowerCase();
  const attached = await Tools.Files.list(OPERIT_CLEAN_ON_EXIT_DIR).catch(() => null);
  const ours = ({ name: n, isDirectory }) =>
    !isDirectory && n.startsWith('attachment_') && n.toLowerCase().endsWith(ending);
  const files = ending && attached ? attached.entries.filter(ours) : [];
  // Operit tells the time of a file without its year.
  const time = (file) => Date.parse(`${file.lastModified} 2000`) || 0;
  files.sort((a, b) => time(b) - time(a));
  if (!files.length) throw new Trouble('no_file', { path: given });
  return `${OPERIT_CLEAN_ON_EXIT_DIR}/${files[0].name}`;
}

/** Sends the file `path` to the server for a call that will name it. */
async function sent(path, name) {
  await ready();
  const answer = await Tools.Net.uploadFile({
    url: `${address()}/blobs`,
    method: 'POST',
    headers: { Authorization: `Bearer ${token}` },
    files: [
      {
        field_name: 'file',
        file_path: path,
        content_type: 'application/octet-stream',
        file_name: name,
      },
    ],
  });
  return read({ status: answer.statusCode, text: String(answer.content || '') });
}

// ---------------------------------------------------------------- the documents of makers

/** Brings the file at the address `from` of the internet to the server; it is called `kind`. */
async function brought(from, kind, accept) {
  if (!outside(from)) throw new Trouble('no_page', { url: from });
  const path = `${OPERIT_CLEAN_ON_EXIT_DIR}/sikkatu_${newKey()}.${kind}`;
  const headers = { 'User-Agent': AS_BROWSER, Accept: accept };
  try {
    await Tools.Files.download({ url: from, destination: path, environment: 'android', headers });
  } catch (e) {
    throw new Trouble('no_download', { url: from, why: why(e) });
  }
  try {
    return await sent(path, nameOf(from));
  } finally {
    Tools.Files.deleteFile(path, false, 'android').catch(() => {});
  }
}

/** What a page of the internet takes the package for: some give a program nothing. */
const AS_BROWSER =
  'Mozilla/5.0 (Linux; Android 13; Tablet) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36';

/** Who searches the internet: pages with plain links to what was found. */
const ENGINES = [
  (query) => `https://html.duckduckgo.com/html/?q=${query}`,
  (query) => `https://www.bing.com/search?q=${query}`,
];

/** How many links an answer has, and how long the words of one may be. */
const LINKS = 12;
const WORDS = 200;

/** A text of letters and figures that stands for another one. */
function unpacked(text) {
  const signs = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
  let [bits, held, out] = [0, 0, ''];
  for (const sign of text) {
    held = ((held << 6) | signs.indexOf(sign)) & 0xffffff;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out += String.fromCharCode((held >> bits) & 0xff);
    }
  }
  return out;
}

/** Where a link of a page of results leads; '' for one of the page itself. */
function leads(url) {
  const to = /[?&]uddg=([^&]+)/.exec(url);
  if (to) return decodeURIComponent(to[1]);
  const packed = /bing\.com\/ck\/a.*[?&]u=a1([\w-]+)/.exec(url);
  if (packed) return unpacked(packed[1]);
  const own = /^https?:\/\/([\w-]+\.)*(duckduckgo|bing|microsoft|msn|live)\.com([/?#]|$)/;
  return /^https?:\/\//.test(url) && !own.test(url) ? url : '';
}

/** The links of a page as it is sent, without a browser to show it. */
function linksOf(html) {
  const signs = { amp: '&', quot: '"', lt: '<', gt: '>', nbsp: ' ' };
  const plain = (text) =>
    text
      .replace(/<[^>]*>/g, '')
      .replace(/&#(x?)([0-9a-f]+);/gi, (_, x, n) => String.fromCodePoint(parseInt(n, x ? 16 : 10)))
      .replace(/&(\w+);/g, (sign, name) => signs[name] || sign);
  const all = html.matchAll(/<a\b[^>]*\bhref="([^"]+)"[^>]*>([\s\S]*?)<\/a>/g);
  return [...all].map(([, url, text]) => ({
    url: plain(url).replace(/^\/\//, 'https://'),
    text: plain(text).replace(/\s+/g, ' ').trim(),
  }));
}

/** What the links of a page of results lead to, files in PDF first: each with its title and what
    is said of it. */
function foundOn(links) {
  const all = new Map();
  for (const { url, text } of links) {
    const to = leads(String(url));
    const words = String(text).trim().slice(0, WORDS);
    if (!to || !words) continue;
    const one = all.get(to);
    if (!one) all.set(to, { url: to, title: words, pdf: /\.pdf([?#]|$)/i.test(to) });
    // The address stands there once more by itself.
    else if (words.length > 40 && words.includes(' ') && words !== one.title) one.about = words;
  }
  const found_ = [...all.values()];
  return [...found_.filter((l) => l.pdf), ...found_.filter((l) => !l.pdf)].slice(0, LINKS);
}

/** Searches the internet for `query`: first as a plain request, then as a browser does. */
async function searched(query) {
  const words = encodeURIComponent(query);
  const plain = async (url) => {
    const more = { method: 'GET', headers: { 'User-Agent': AS_BROWSER }, connect_timeout: 10, read_timeout: 20 };
    return linksOf(String((await Tools.Net.http({ url, ...more })).content || ''));
  };
  const shown = async (url) => (await Tools.Net.visit({ url })).links || [];
  const ways = [[plain, ENGINES[0]], ...ENGINES.map((engine) => [shown, engine])];
  let trouble = '';
  for (const [look, engine] of ways) {
    try {
      const links = foundOn(await look(engine(words)));
      if (links.length) return links;
    } catch (e) {
      trouble = why(e);
    }
  }
  throw new Trouble('no_search', { why: trouble || '0' });
}

/** Whether an address is one of the internet, and none of this device or of the home. */
const outside = (url) =>
  /^https?:\/\/[^/\s@]+\.[a-z][a-z0-9-]*(:\d+)?([/?#]|$)/i.test(url) &&
  !/^https?:\/\/([^/]*\.)?(localhost|local|lan|home|internal)(:\d+)?([/?#]|$)/i.test(url);

/** What the file at `url` is called. */
function nameOf(url) {
  const last = url.split(/[?#]/)[0].split('/').pop();
  let name = last;
  try {
    name = decodeURIComponent(last);
  } catch (_) {
    // It stays as it is.
  }
  name = name.replace(/[\\/:*?"<>|\s]+/g, '_').slice(-100);
  return /\.pdf$/i.test(name) ? name : `${name || 'document'}.pdf`;
}

const SERVICES = {
  async search({ query }) {
    return result({ ok: true, links: await searched(query) }, say('found'));
  },

  async fetch({ url }) {
    const from = String(url).trim();
    const it = await brought(from, 'pdf', 'application/pdf,*/*');
    if (it.ok === false) return result(it);
    // A page that leads to the file is no file.
    if (!it.pdf) throw new Trouble('no_pdf', { url: from });
    return { ok: true, blob: it.blob, file: nameOf(from), size: it.size };
  },

  // The program says what it wants next: a list of stations, another one, the file of the nearest.
  async climate({ project, lat, lon, url }) {
    const args = { project };
    if (lat !== undefined && lon !== undefined) args.at = [Number(lat), Number(lon)];
    let next = url === undefined ? null : { url: String(url).trim(), as: 'blob' };
    const lists = [];
    let stations = [];
    for (;;) {
      if (next) {
        const it = await brought(next.url, next.as === 'lists' ? 'kml' : 'zip', '*/*');
        if (it.ok === false) return result(it);
        if (next.as !== 'lists') {
          const done = await call('mep_climate', { ...args, blob: it.blob, file: nameOf(next.url) });
          return done.result ? { ...done, stations } : done;
        }
        lists.push(it.blob);
      }
      const now = await call('mep_climate', { ...args, lists: lists.length ? lists : undefined });
      if (!now.result || !now.result.next) return now;
      ({ next, stations } = now.result);
    }
  },

  async skill({ name }) {
    const answer = await ask('GET', `/skills/${encodeURIComponent(name)}`, {}, true);
    return result(answer.status === 200 ? { ok: true, skill: answer.text } : read(answer));
  },

  async job({ job }) {
    // A scan needs to be known whose eyes there are.
    if (await borrows()) await lent();
    const now = await ended(job);
    if (now.state === 'running') return running(now);
    return result(now.reply || now);
  },

  async upload({ path: given }) {
    const path = await found(given);
    const it = await sent(path, path.split('/').pop());
    // It is another file than was named: the user may have meant another one still.
    return result(it, path === given || !it.blob ? '' : say('took', { path }));
  },

  async save({ project, path }) {
    return { ok: true, saved: await keep(project, path) };
  },

  async more_room({ tokens }) {
    const given = Math.round(Number(tokens)) || 0;
    return { ok: true, limits: await moreRoom(given || ENOUGH, given > 0) };
  },
};

/** Runs the tool `name` with what the model gave it. */
async function run(name, given) {
  try {
    const service = SERVICES[name];
    return await (service ? service(argumentsOf(name, given || {})) : call(name, given || {}));
  } catch (e) {
    return { success: false, message: why(e) };
  }
}

/** The key of the page with the house, the server being started first if need be. */
async function pageKey(tell) {
  await ready(tell);
  return read(await ask('GET', '/view/key', {}, true)).key;
}

/** Looks for the server anew: a page that lost it asks. */
function forget() {
  server = null;
}

module.exports = { run, keep, folder, say, lang, address, pageKey, forget, cad, copied, why };
