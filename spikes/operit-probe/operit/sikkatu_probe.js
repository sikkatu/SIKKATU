// SPDX-License-Identifier: AGPL-3.0-or-later
// S-OPERIT, routes B and C: an Operit package that reaches the probe over HTTP on 127.0.0.1
// (route B, Tools.Net.http) and over the terminal of Operit (route C, terminal.hiddenExec and a
// visible terminal session). Every tool writes what it saw to probe.log (POST /note, or
// `probe note` through the terminal when the HTTP server is down), and `probe report` turns
// that into the S-OPERIT table. Russian texts are the point: they must arrive unchanged.
/* METADATA
{
  "name": "sikkatu_probe",
  "version": "0.1.0",
  "display_name": {"ru": "Sikkatu: проба связи", "en": "Sikkatu: connection probe", "default": "Sikkatu: connection probe"},
  "description": "Проба S-OPERIT: связь Operit с Sikkatu по HTTP на 127.0.0.1:8790 (маршрут B) и через терминал (маршрут C). Каждый инструмент пишет увиденное в журнал probe.log.",
  "author": ["Sikkatu"],
  "category": "Development",
  "env": [
    {"name": "SIKKATU_PROBE_TOKEN", "description": "Токен HTTP-сервера пробы (файл ~/sikkatu-probe/token). Пусто — пакет прочтёт файл через терминал.", "required": false},
    {"name": "SIKKATU_PROBE_BIN", "description": "Путь к probe в Linux Operit. Пусто — /root/sikkatu-probe/probe.", "required": false}
  ],
  "tools": [
    {"name": "run_all", "description": "Все проверки маршрутов B и C подряд (около 5 минут). Возвращает таблицу итогов.", "parameters": []},
    {"name": "http_health", "description": "Маршрут B: GET /health сервера пробы.", "parameters": []},
    {"name": "http_call", "description": "Маршрут B: вызовы model.summary, echo и design.run по HTTP; сверяет кириллицу и отказ.", "parameters": []},
    {"name": "http_wait_sync", "description": "Маршрут B: синхронный вызов wait на seconds секунд (по умолчанию 70) — дождётся ли HTTP-инструмент Operit.", "parameters": [
      {"name": "seconds", "description": "Сколько секунд ждать, по умолчанию 70", "type": "number", "required": false}
    ]},
    {"name": "http_async", "description": "Маршрут B: wait на seconds секунд (по умолчанию 70) как задача ?async=1, опрос /jobs раз в 5 с до готовности.", "parameters": [
      {"name": "seconds", "description": "Сколько секунд ждать, по умолчанию 70", "type": "number", "required": false}
    ]},
    {"name": "http_async_start", "description": "Маршрут B: запускает wait на seconds секунд как задачу и сразу возвращает её номер job. Дальше вызывайте http_job с этим номером, пока state не станет done.", "parameters": [
      {"name": "seconds", "description": "Сколько секунд ждать, по умолчанию 70", "type": "number", "required": false}
    ]},
    {"name": "http_job", "description": "Маршрут B: состояние задачи job (running или done с ответом).", "parameters": [
      {"name": "job", "description": "Номер задачи, например j-1", "type": "string", "required": true}
    ]},
    {"name": "term_catalog", "description": "Маршрут C: probe call ops.catalog и model.summary через скрытый терминал; сверяет кириллицу и код выхода.", "parameters": []},
    {"name": "term_wait", "description": "Маршрут C: probe call wait на seconds секунд (по умолчанию 70) через скрытый терминал.", "parameters": [
      {"name": "seconds", "description": "Сколько секунд ждать, по умолчанию 70", "type": "number", "required": false}
    ]},
    {"name": "term_big", "description": "Маршрут C: probe call big на 1 МиБ через скрытый терминал; проверяет, что пришли все 16384 строки по порядку.", "parameters": []},
    {"name": "term_fail", "description": "Маршрут C: probe call fail — виден ли код выхода 6.", "parameters": []},
    {"name": "term_actor", "description": "Маршрут C: вызов без --as-agent через скрытый терминал и через видимый терминал — кем probe считает вызывающего.", "parameters": []}
  ]
}
*/

var PORT = 8790;
var BASE = "http://127.0.0.1:" + PORT;
var VIA = "operit-package";
var EXECUTOR = "sikkatu-probe";
// Must equal "summary" in spikes/operit-probe/texts.json (a test of the probe checks it).
var SUMMARY = "Дом 9 × 12 м, два этажа, четыре спальни; «Спальня 12,5 м²»; бетон B25, арматура А500С — ёлка, щука, съезд.";
var PROJECT = "дом-1";
var ECHO_TEXT = "ёлка «щи» — 12,5 м², съезд, ъ";
var ECHO_KEY = "этаж";
var BIG_BYTES = 1048576;
var BIG_LINES = 16384;

function env(key) {
    var v = (typeof getEnv === "function") ? getEnv(key) : undefined;
    return (v === undefined || v === null) ? "" : String(v).trim();
}

function bin() {
    return env("SIKKATU_PROBE_BIN") || "/root/sikkatu-probe/probe";
}

function dirOf(path) {
    var i = path.lastIndexOf("/");
    return i > 0 ? path.substring(0, i) : ".";
}

function q(s) {
    return "'" + String(s).replace(/'/g, "'\\''") + "'";
}

function seconds(params, fallback) {
    var n = Number(params && params.seconds);
    return (isFinite(n) && n > 0) ? n : fallback;
}

function since(t0) {
    return Math.round((Date.now() - t0) / 100) / 10;
}

function hasCyrillic(s) {
    return /[Ѐ-ӿ]/.test(String(s || ""));
}

function errText(e) {
    if (e === undefined || e === null) {
        return "";
    }
    return String(e.message !== undefined ? e.message : e);
}

// --- route C: the terminal of Operit --------------------------------------------------------

function asData(d) {
    if (typeof d === "string") {
        try {
            return JSON.parse(d);
        } catch (_e) {
            return { output: d };
        }
    }
    return d || {};
}

// hiddenExec resolves on exit 0 and on a time-out, and rejects on any other exit with the
// result in error.data; both come back here as one shape.
async function sh(cmd, timeoutMs) {
    var t0 = Date.now();
    var r;
    var rejected = null;
    try {
        r = await Tools.System.terminal.hiddenExec(cmd, { executorKey: EXECUTOR, timeoutMs: timeoutMs || 120000 });
    } catch (e) {
        rejected = errText(e);
        r = e ? e.data : undefined;
    }
    r = asData(r);
    return {
        output: String(r.output === undefined ? "" : r.output),
        exitCode: (typeof r.exitCode === "number") ? r.exitCode : (r.exitCode !== undefined ? Number(r.exitCode) : null),
        timedOut: r.timedOut === true,
        rejected: rejected,
        seconds: since(t0)
    };
}

// The reply of `probe call` is the last line of its output that is a JSON object with "ok"
// (a terminal session may put a prompt or escape codes in front of it).
function lastReply(output) {
    var lines = String(output).replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "").split(/\r?\n/);
    for (var i = lines.length - 1; i >= 0; i--) {
        var l = lines[i].replace(/\r/g, "").trim();
        var at = l.indexOf("{");
        while (at >= 0) {
            try {
                var v = JSON.parse(l.substring(at));
                if (v && typeof v.ok === "boolean") {
                    return v;
                }
            } catch (_e) {
                // not the reply
            }
            at = l.indexOf("{", at + 1);
        }
    }
    return null;
}

function probeCmd(args) {
    return q(bin()) + " " + args;
}

// --- route B: HTTP on 127.0.0.1 -------------------------------------------------------------

var tokenCache = null;

async function token() {
    if (tokenCache !== null) {
        return tokenCache;
    }
    var t = env("SIKKATU_PROBE_TOKEN");
    var from = "env";
    if (!t) {
        var r = await sh("cat " + q(dirOf(bin()) + "/token"), 15000);
        t = r.exitCode === 0 ? r.output.trim() : "";
        from = t ? "file" : "none";
    }
    tokenCache = { value: t, from: from };
    return tokenCache;
}

async function http(method, path, body, opts) {
    opts = opts || {};
    var headers = { "X-Sikkatu-Via": VIA };
    if (!opts.noToken) {
        headers.Authorization = "Bearer " + (await token()).value;
    }
    var req = {
        url: BASE + path,
        method: method,
        headers: headers,
        connect_timeout: 5,
        read_timeout: opts.readTimeoutS || 30
    };
    if (body !== undefined) {
        req.body = JSON.stringify(body);
    }
    var t0 = Date.now();
    try {
        var r = await Tools.Net.http(req);
        var json = null;
        try {
            json = JSON.parse(r.content);
        } catch (_e) {
            json = null;
        }
        return { status: r.statusCode, json: json, text: r.content, seconds: since(t0), error: null };
    } catch (e) {
        return { status: null, json: null, text: "", seconds: since(t0), error: errText(e) };
    }
}

// --- the journal ------------------------------------------------------------------------------

async function note(facts) {
    var r = await http("POST", "/note", facts);
    if (r.status === 200) {
        return "http";
    }
    var t = await sh(probeCmd("note " + q(JSON.stringify(facts))), 15000);
    return t.exitCode === 0 ? "terminal" : "lost: " + (r.error || r.status) + " / " + (t.rejected || t.exitCode);
}

async function finish(facts, verdict) {
    facts.note_via = await note(facts);
    facts.verdict = verdict ? "работает" : "не работает";
    return facts;
}

// --- the tools --------------------------------------------------------------------------------

async function http_health() {
    var r = await http("GET", "/health", undefined, { noToken: true });
    var facts = {
        route: "B", tool: "http_health", status: r.status, seconds: r.seconds, error: r.error,
        ok: !!(r.json && r.json.ok === true), version: r.json ? r.json.version : null
    };
    return finish(facts, facts.ok);
}

async function http_call() {
    var tok = await token();
    var s = await http("POST", "/call", { op: "model.summary", project: PROJECT });
    var res = (s.json && s.json.result) || {};
    var data = {};
    data[ECHO_KEY] = 2;
    var e = await http("POST", "/call", { op: "echo", args: { text: ECHO_TEXT, data: data, count: 3 } });
    var eargs = (e.json && e.json.result && e.json.result.args) || {};
    var d = await http("POST", "/call", { op: "design.run", project: PROJECT });
    var derr = (d.json && d.json.error) || {};
    var u = await http("GET", "/ops", undefined, { noToken: true });
    var facts = {
        route: "B", tool: "http_call", token_from: tok.from,
        status: s.status, error: s.error,
        summary_same: res.text === SUMMARY,
        project_same: res.project === PROJECT,
        echo_same: eargs.text === ECHO_TEXT && !!eargs.data && eargs.data[ECHO_KEY] === 2,
        refusal_status: d.status, refusal_code: derr.code || null,
        refusal_message_cyrillic: hasCyrillic(derr.message),
        unauthorized_status: u.status
    };
    if (!facts.summary_same) {
        facts.summary_seen = res.text === undefined ? null : String(res.text);
    }
    facts.cyrillic_same = facts.summary_same && facts.project_same && facts.echo_same;
    return finish(facts, facts.cyrillic_same && d.status === 403 && derr.code === "gate-blocked" && u.status === 401);
}

async function http_wait_sync(params) {
    var n = seconds(params, 70);
    var r = await http("POST", "/call", { op: "wait", args: { seconds: n } }, { readTimeoutS: n + 60 });
    var facts = {
        route: "B", tool: "http_wait_sync", asked_s: n, status: r.status, seconds: r.seconds,
        completed: !!(r.json && r.json.ok === true), error: r.error
    };
    return finish(facts, facts.completed);
}

async function startJob(n) {
    var r = await http("POST", "/call?async=1", { op: "wait", args: { seconds: n } });
    return { status: r.status, job: r.json ? r.json.job : null, error: r.error };
}

async function http_async(params) {
    var n = seconds(params, 70);
    var t0 = Date.now();
    var st = await startJob(n);
    var facts = { route: "B", tool: "http_async", asked_s: n, status_start: st.status, job: st.job, error: st.error };
    var polls = 0;
    var state = null;
    var reply = null;
    while (st.job && Date.now() - t0 < (n + 120) * 1000) {
        await Tools.System.sleep(5000);
        var p = await http("GET", "/jobs/" + st.job);
        polls += 1;
        state = p.json ? p.json.state : ("http " + p.status + " " + (p.error || ""));
        if (state === "done") {
            reply = p.json.reply;
            break;
        }
    }
    facts.polls = polls;
    facts.state = state;
    facts.seconds = since(t0);
    facts.completed = !!(reply && reply.ok === true);
    return finish(facts, facts.completed && facts.seconds >= n - 1);
}

async function http_async_start(params) {
    var n = seconds(params, 70);
    var st = await startJob(n);
    var facts = { route: "B", tool: "http_async_start", asked_s: n, status: st.status, job: st.job, error: st.error };
    facts = await finish(facts, st.status === 202 && !!st.job);
    facts.next = "вызовите http_job с job=" + st.job + " (раз в 10–20 с), пока state не станет done";
    return facts;
}

async function http_job(params) {
    var job = String((params && params.job) || "").trim();
    var r = await http("GET", "/jobs/" + encodeURIComponent(job));
    var j = r.json || {};
    var facts = {
        route: "B", tool: "http_job", job: job, status: r.status, state: j.state || null,
        elapsed_ms: j.elapsed_ms === undefined ? null : j.elapsed_ms,
        completed: !!(j.reply && j.reply.ok === true), error: r.error
    };
    return finish(facts, r.status === 200);
}

async function term_catalog() {
    var c = await sh(probeCmd("call ops.catalog --as-agent --via hiddenExec"), 60000);
    var cr = lastReply(c.output);
    var s = await sh(probeCmd("call model.summary --project " + q(PROJECT) + " --as-agent --via hiddenExec"), 60000);
    var sr = lastReply(s.output);
    var res = (sr && sr.result) || {};
    var facts = {
        route: "C", tool: "term_catalog", bin: bin(),
        exit_code: c.exitCode, rejected: c.rejected, seconds: c.seconds,
        ops: (cr && cr.result && cr.result.ops) ? cr.result.ops.length : null,
        summary_exit: s.exitCode,
        summary_same: res.text === SUMMARY,
        project_same: res.project === PROJECT
    };
    if (cr === null) {
        facts.output_head = c.output.substring(0, 300);
    }
    facts.cyrillic_same = facts.summary_same && facts.project_same;
    return finish(facts, c.exitCode === 0 && facts.cyrillic_same);
}

async function term_wait(params) {
    var n = seconds(params, 70);
    var r = await sh(probeCmd("call wait --args " + q(JSON.stringify({ seconds: n })) + " --as-agent --via hiddenExec"), (n + 230) * 1000);
    var rep = lastReply(r.output);
    var facts = {
        route: "C", tool: "term_wait", asked_s: n, exit_code: r.exitCode, timed_out: r.timedOut,
        rejected: r.rejected, seconds: r.seconds,
        progress_lines: (r.output.match(/: \d+ \S+ \S+ \d+/g) || []).length,
        completed: !!(rep && rep.ok === true)
    };
    return finish(facts, facts.completed && facts.seconds >= n - 1);
}

async function term_big() {
    var r = await sh(probeCmd("call big --args " + q(JSON.stringify({ bytes: BIG_BYTES })) + " --as-agent --via hiddenExec"), 180000);
    var out = r.output;
    var lines = out.split("\n");
    var tail = "";
    for (var k = 0; k < 55; k++) {
        tail += "x";
    }
    var good = 0;
    var firstBad = null;
    for (var i = 0; i < BIG_LINES; i++) {
        var want = String(i + 1);
        while (want.length < 7) {
            want = "0" + want;
        }
        if (lines[i] === want + " " + tail) {
            good += 1;
        } else if (firstBad === null) {
            firstBad = { line: i + 1, seen: lines[i] === undefined ? null : String(lines[i]).substring(0, 80) };
        }
    }
    var rep = lastReply(out);
    var facts = {
        route: "C", tool: "term_big", exit_code: r.exitCode, rejected: r.rejected, seconds: r.seconds,
        output_chars: out.length, lines_total: lines.length, lines_good: good, first_bad: firstBad,
        reply_lines: (rep && rep.result) ? rep.result.lines : null,
        reply_sha256: (rep && rep.result) ? rep.result.sha256 : null
    };
    facts.lines_ok = good === BIG_LINES && facts.reply_lines === BIG_LINES;
    return finish(facts, facts.lines_ok);
}

async function term_fail() {
    var r = await sh(probeCmd("call fail --as-agent --via hiddenExec"), 60000);
    var rep = lastReply(r.output);
    var facts = {
        route: "C", tool: "term_fail", exit_code: r.exitCode, rejected: r.rejected !== null,
        rejection: r.rejected, code: (rep && rep.error) ? rep.error.code : null,
        message_cyrillic: !!(rep && rep.error && hasCyrillic(rep.error.message))
    };
    return finish(facts, r.exitCode === 6 && facts.code === "op-failed");
}

async function term_actor() {
    var h = await sh(probeCmd("call echo --args " + q("{\"n\":1}") + " --via hiddenExec-no-flag"), 60000);
    var facts = { route: "C", tool: "term_actor", hidden_exit: h.exitCode, hidden_reply: lastReply(h.output) !== null };
    try {
        var s = await Tools.System.terminal.create("sikkatu-probe");
        var p = await Tools.System.terminal.exec(s.sessionId, probeCmd("call echo --args " + q("{\"n\":2}") + " --via pty-no-flag"), 60000);
        facts.pty_exit = p.exitCode;
        facts.pty_reply = lastReply(p.output) !== null;
    } catch (e) {
        facts.pty_error = errText(e);
        var d = asData(e ? e.data : undefined);
        facts.pty_exit = (typeof d.exitCode === "number") ? d.exitCode : null;
    }
    facts.see = "кем probe счёл вызов — в probe.log (actor), раздел 6 отчёта";
    return finish(facts, h.exitCode === 0);
}

async function run_all() {
    var t0 = Date.now();
    var steps = [
        ["http_health", http_health], ["http_call", http_call], ["http_wait_sync", http_wait_sync],
        ["http_async", http_async], ["term_catalog", term_catalog], ["term_wait", term_wait],
        ["term_big", term_big], ["term_fail", term_fail], ["term_actor", term_actor]
    ];
    var table = [];
    for (var i = 0; i < steps.length; i++) {
        var f;
        try {
            f = await steps[i][1]({});
        } catch (e) {
            f = { tool: steps[i][0], verdict: "ошибка пакета", error: errText(e) };
        }
        table.push({ tool: steps[i][0], verdict: f.verdict, seconds: f.seconds === undefined ? null : f.seconds, note_via: f.note_via });
    }
    return { minutes: Math.round((Date.now() - t0) / 6000) / 10, results: table, report: "в терминале: bash spikes/operit-probe/run.sh report" };
}

function wrap(fn) {
    return function (params) {
        return fn(params || {}).then(function (r) {
            complete(r);
        }, function (e) {
            complete({ success: false, message: "сбой пакета: " + errText(e) });
        });
    };
}

exports.run_all = wrap(run_all);
exports.http_health = wrap(http_health);
exports.http_call = wrap(http_call);
exports.http_wait_sync = wrap(http_wait_sync);
exports.http_async = wrap(http_async);
exports.http_async_start = wrap(http_async_start);
exports.http_job = wrap(http_job);
exports.term_catalog = wrap(term_catalog);
exports.term_wait = wrap(term_wait);
exports.term_big = wrap(term_big);
exports.term_fail = wrap(term_fail);
exports.term_actor = wrap(term_actor);
