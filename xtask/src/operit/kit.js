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

/** How long one request waits for a call, and a tool for all of it, seconds. */
const AT_ONCE = 50;
const PATIENCE = 600;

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
  const mode = setting('SIKKATU_LLM', '');
  const run = [
    names,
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

// ---------------------------------------------------------------- the calls

/** Waits for the end of the call `job` until the time `end`: the answer of `/jobs`. */
async function ended(job, end) {
  for (;;) {
    const left = Math.round((end - Date.now()) / 1000);
    const wait = Math.max(0, Math.min(AT_ONCE, left));
    const path = `/jobs/${encodeURIComponent(job)}?wait=${wait}`;
    const now = read(await ask('GET', path, { wait }, true));
    if (now.state !== 'running' || left <= 0) return now;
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
  if (reply.ok === false) return { success: false, message: JSON.stringify(reply) };
  return note ? { note, ...reply } : reply;
}

/** What the package says of a call that is still at work. */
const running = (now) => result({ ok: true, ...now }, say('running', { job: now.job }));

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
  const { reads, shows } = MADE.tools[tool];
  const args = argumentsOf(tool, given);
  const path = `/tools/${tool}?wait=${AT_ONCE}`;
  const headers = { 'Idempotency-Key': newKey() };
  const more = { body: JSON.stringify(args), headers, wait: AT_ONCE };
  const answer = await ask('POST', path, more, reads);
  let reply = read(answer);
  if (answer.status === 202) {
    const now = await ended(reply.job, Date.now() + PATIENCE * 1000);
    if (now.state === 'running') return running(now);
    reply = now.reply || now;
  }
  if (tool === 'out_publish') reply = await inSight(args, reply);
  const project = String(args.project || '').replace(/&/g, '&amp;').replace(/"/g, '&quot;');
  // What an analysis has found is best seen in the house itself.
  const look = typeof shows === 'string' ? ` look="${shows}"` : '';
  const tag = `<sikkatu project="${project}"${look}></sikkatu>`;
  return result(reply, MADE.cards && shows ? say('show', { tag }) : '');
}

/** The files of the release of `project`, by their paths. */
async function released(project) {
  const path = `/files/${encodeURIComponent(project)}/out/manifest.json`;
  const answer = await ask('GET', path, {}, true);
  const files = answer.status === 200 ? read(answer).files : [];
  if (!files.length) throw new Trouble('no_files', { project });
  return files.map((f) => String(f.path));
}

/** Puts the file `path` of `project`, or all of them, where the user finds it. */
async function keep(project, path) {
  const files = path ? [path] : await released(project);
  // Names a folder of Android cannot have.
  const folder = `${DOWNLOADS}/${String(project).replace(/[\\/:*?"<>|]/g, '_')}`;
  const kept = [];
  for (const file of files) {
    const names = ['files', project, 'out', ...file.split('/')];
    if (names.includes('..')) throw new Trouble('no_file', { path: file });
    await ready();
    const destination = `${folder}/${file}`;
    await Tools.Files.download({
      url: `${address()}/${names.map(encodeURIComponent).join('/')}`,
      destination,
      environment: 'android',
      headers: { Authorization: `Bearer ${token}` },
    });
    kept.push(destination);
  }
  return kept;
}

const SERVICES = {
  async skill({ name }) {
    const answer = await ask('GET', `/skills/${encodeURIComponent(name)}`, {}, true);
    return result(answer.status === 200 ? { ok: true, skill: answer.text } : read(answer));
  },

  async job({ job }) {
    const now = await ended(job, Date.now() + PATIENCE * 1000);
    if (now.state === 'running') return running(now);
    return result(now.reply || now);
  },

  async upload({ path }) {
    const there = await Tools.Files.exists(path);
    if (!there || !there.exists || there.isDirectory) throw new Trouble('no_file', { path });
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
          file_name: path.split('/').pop(),
        },
      ],
    });
    return result(read({ status: answer.statusCode, text: String(answer.content || '') }));
  },

  async save({ project, path }) {
    return { ok: true, saved: await keep(project, path) };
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

module.exports = { run, keep, say, lang, address, pageKey, forget, cad, copied, why };
