// Checks everythingwp against a real browser. Chrome is the judge: it opens each page as the
// phone that the report names, and anything the audit states differently fails the test.
//
//   node practice/browser.mjs                       awkward pages from a small server here
//   node practice/browser.mjs --only slow           only the awkward pages with this in their name
//   node practice/browser.mjs https://example.com/  a real page you're allowed to test
//
// Needs Playwright with Chromium. EWP_PROGRAM picks another copy of the program.
import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const { chromium } = createRequire(import.meta.url)('playwright');
const HERE = dirname(fileURLToPath(import.meta.url));
const PROGRAM = process.env.EWP_PROGRAM || join(HERE, '../target/debug/everythingwp');
const PHONE = { viewport: { width: 412, height: 823 }, deviceScaleFactor: 2.625, isMobile: true, hasTouch: true };
const LARGE = 300 * 1024;
const YEAR = 'max-age=31536000';

// ---- Awkward pages. Each is written the way real themes and plugins write them. ----

const set = (n) => `/${n}-300.jpg 300w, /${n}-768.jpg 768w, /${n}-1536.jpg 1536w, /${n}-2560.jpg 2560w`;
const PAGES = {
  'plain images': '<img src="/a.jpg"><img src="/b.jpg" loading="lazy">',
  'sizes for the whole width': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="100vw">`,
  'no sizes': `<img src="/a-2560.jpg" srcset="${set('a')}">`,
  'sizes from WordPress': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="(max-width: 2560px) 100vw, 2560px">`,
  'tall-screen sizes': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="(max-aspect-ratio: 3/2) 150vh, 100vw">`,
  'sizes in rem and calc': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="10rem"><img src="/b-2560.jpg" srcset="${set('b')}" sizes="calc(50vw - 1rem)">`,
  'sizes with or': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="(min-width: 900px), (max-width: 500px) 20vw, 100vw">`,
  'sizes with not': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="not all and (min-width: 900px) 20vw, 100vw">`,
  'sizes in newer writing': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="(width <= 600px) 20vw, 100vw">`,
  'broken sizes': `<img src="/a-2560.jpg" srcset="${set('a')}" sizes="20%, 30vw">`,
  'automatic sizes': `<div style="width:120px"><img width="2560" height="1700" style="width:100%;height:auto" loading="lazy" src="/a-2560.jpg" srcset="${set('a')}" sizes="auto, 100vw"></div>`,
  'sharpness list': '<img src="/a.jpg" srcset="/a2.jpg 2x, /a3.jpg 3x">',
  'picture by width': '<picture><source media="(min-width: 800px)" srcset="/wide.jpg"><source media="(max-width: 799px)" srcset="/phone.jpg"><img src="/old.jpg"></picture>',
  'picture by format': '<picture><source type="image/jxl" srcset="/a.jxl"><source type="image/avif" srcset="/a.avif"><img src="/a.jpg"></picture>',
  'image hidden on phones': '<style>@media(max-width:767px){.elementor-hidden-mobile{display:none}}</style><div class="elementor-hidden-mobile"><img loading="lazy" src="/hidden.jpg"></div><img src="/a.jpg">',
  'delayed by a plugin': '<img class="lazy" src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" data-src="/a.jpg"><script>document.querySelectorAll("img.lazy").forEach(i=>i.src=i.dataset.src)</script>',
  'image without script': '<noscript><img src="/never.jpg"></noscript><img src="/a.jpg">',
  'image in a template': '<template><img src="/never.jpg"></template><img src="/a.jpg">',
  'image named twice': '<img src="/a.jpg"><img src="/a.jpg#again"><img src="a.jpg">',
  'phone gets another file': '<img src="/for-phones.jpg">',
  'missing image': '<img src="/missing.jpg"><img src="/a.jpg">',
  'image early': { head: `<link rel="preload" as="image" href="/hero.jpg"><link rel="preload" as="image" href="/b-2560.jpg" imagesrcset="${set('b')}" imagesizes="100vw">`, body: `<img src="/hero.jpg"><img src="/b-2560.jpg" srcset="${set('b')}" sizes="100vw">` },
  'scripts of every kind': { head: '<script src="/hold.js"></script><script defer src="/defer.js"></script><script async src="/async.js"></script><script type="module" src="/module.js"></script><script nomodule src="/old.js"></script><script type="text/plain" src="/consent.js"></script><script type="litespeed/javascript" src="/later.js"></script><script type="abc123-text/javascript" src="/rocket.js"></script><script type="application/javascript" src="/hold2.js"></script><script type="speculationrules">{}</script>', body: '<script src="/end.js"></script>' },
  'styles of every kind': { head: '<link rel="stylesheet" href="/a.css"><link rel="stylesheet" href="/print.css" media="print"><link rel="stylesheet" href="/swap.css" media="print" onload="this.media=\'all\'"><link rel="stylesheet" href="/wide.css" media="(min-width: 800px)"><link rel="stylesheet" href="/small.css" media="only screen and (max-width: 768px)"><link rel="stylesheet" href="/screen.css" media="screen"><link rel="stylesheet" href="/both.css" media="screen, print"><link rel="alternate stylesheet" title="x" href="/other.css"><link rel="stylesheet" href="/off.css" disabled><link rel="stylesheet" type="text/less" href="/no.less">', body: '<p>Text</p>' },
  'files fetched early': { head: '<link rel="preload" as="style" href="/early.css" onload="this.onload=null;this.rel=\'stylesheet\'"><link rel="preload" as="script" href="/early.js"><link rel="preload" as="font" type="font/woff2" crossorigin href="/a.woff2"><link rel="modulepreload" href="/mod.js"><link rel="prefetch" href="/next.js"><link rel="preconnect" href="/"><link rel="preload" as="image" href="/wide-only.jpg" media="(min-width: 900px)">', body: '<p>Text</p><script src="/early.js"></script>' },
  'another base address': { head: '<base href="/sub/"><link rel="stylesheet" href="a.css">', body: '<img src="c.jpg"><img src="/d.jpg">' },
  'files not compressed': { head: '<link rel="stylesheet" href="/raw.css"><link rel="stylesheet" href="/packed.css">', body: '<script defer src="/raw.js"></script>' },
  'only browsers get compression': { head: '<link rel="stylesheet" href="/ua-packed.css">', body: '<p>Text</p>' },
  'browser caching': { head: '<link rel="stylesheet" href="/year.css"><link rel="stylesheet" href="/nocache.css"><link rel="stylesheet" href="/nostore.css"><link rel="stylesheet" href="/unsaid.css"><link rel="stylesheet" href="/expires.css"><link rel="stylesheet" href="/expired.css"><link rel="stylesheet" href="/zero.css">', body: '<p>Text</p>' },
  'phones get another page': 'phones',
  'two redirects': { redirects: 2, body: '<img src="/a.jpg">' },
  'slow answer': { wait: 700, body: '<img src="/a.jpg">' },
  'arrives in pieces': { pieces: 3000, body: '<p>Text</p>'.repeat(200) },
  'a cookie before the page': { cookie: true, body: '<img src="/a.jpg">' },
  'a slow style': { head: '<link rel="stylesheet" href="/slow-3000.css">', body: '<p>Text</p>' },
  'a slow script in the head': { head: '<script src="/slow-3000.js"></script>', body: '<p>Text</p>' },
  'a slow script and a slower style': { head: '<script src="/slow-2000.js"></script><link rel="stylesheet" href="/slow-3000.css">', body: '<p>Text</p>' },
  'a slow style that is missing': { head: '<link rel="stylesheet" href="/missing-slow-2500.css">', body: '<p>Text</p>' },
  'slow files that hold nothing up': { head: '<script defer src="/slow-2500.js"></script><script async src="/slow-2600.js"></script><link rel="stylesheet" href="/slow-2700.css" media="print">', body: '<p>Text</p><script src="/slow-2800.js"></script>' },
  // Position matters: only what comes before anything to look at keeps a page blank.
  'a slow script before anything to see': '<div class="loader"></div><script src="/slow-3000.js"></script><p>Text</p>',
  'a slow style before anything to see': '<link rel="stylesheet" href="/slow-3000.css"><p>Text</p>',
  'a slow script after a skip link moved off the screen': { body: '<a style="position:absolute; left:-9999px" href="#main">Skip to content</a><script src="/slow-3000.js"></script><p>Text</p>' },
  'a slow script after a skip link that the style hides': { head: '<style>.skip-link{position:absolute;transform:translateY(-200%)}</style>', body: '<a class="skip-link" href="#main">Skip to content</a><script src="/slow-3000.js"></script><p>Text</p>' },
  'a slow script after hidden things': { head: '<style>.screen-reader-text{border:0;clip-path:inset(50%);height:1px;margin:-1px;overflow:hidden;padding:0;position:absolute;width:1px}</style>', body: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 0" width="0" height="0" focusable="false" role="none" style="visibility: hidden; position: absolute; left: -9999px; overflow: hidden;"><defs><filter id="x"></filter></defs></svg><a class="skip-link screen-reader-text" href="#main">Skip to content</a><script src="/slow-3000.js"></script><p>Text</p>' },
  'slow files after a picture': '<img src="/a.jpg"><script src="/slow-3000.js"></script><p>Text</p>',
  'a style that loads a slow one': { head: '<link rel="stylesheet" href="/import-slow.css">', body: '<p>Text</p>' },
  'styles that load each other': { head: '<link rel="stylesheet" href="/two-deep.css">', body: '<p>Text</p>' },
  'a slow style loaded in the page': { head: '<style>@import url("/slow-3000.css");</style>', body: '<p>Text</p>' },
  'a slow style loaded for print': { head: '<link rel="stylesheet" href="/import-print.css">', body: '<p>Text</p>' },
  'a slow print style loaded in the page': { head: '<style>@import url("/slow-2900.css") print;</style>', body: '<p>Text</p>' },
  'a slow style loaded for wide screens': { head: '<style>@import url("/slow-2800.css") (min-width: 900px);</style>', body: '<p>Text</p>' },
  'a slow style loaded on a condition': { head: '<style>@import url("/slow-2700.css") supports(display: none-such);</style>', body: '<p>Text</p>' },
  'a slow style in a layer': { head: '<style>@import url("/slow-2600.css") layer(base) screen;</style>', body: '<p>Text</p>' },
  'missing files': { head: '<link rel="stylesheet" href="/missing.css"><script defer src="/missing.js"></script>', body: '<p>Text</p><img src="/missing.png"><img src="/a.jpg">' },
  'a video that starts by itself': '<video autoplay muted loop playsinline src="/start.mp4"></video><video autoplay muted><source type="video/ogg; codecs=theora" src="/old.ogv"><source type="video/mp4" src="/second.mp4"></video><video preload="none" src="/click.mp4"></video>',
  'pictures behind text': '<div style="height:200px;background-image:url(/back.jpg)">Text</div><div style="height:200px;color:red;background: #fff url(\'/other-back.jpg\') center">Text</div><div style="display:none;background-image:url(/unseen.jpg)">Text</div>',
  'a great many scripts': { body: Array.from({ length: 60 }, (_, i) => `<script defer src="/part-${i}.js"></script>`).join('') },
  // Bot checks that hosts send with a normal status. A browser gets past them by itself.
  'a bot check with a form': { check: '<title>One moment, please...</title></head><body><h1>Please wait while your request is being verified...</h1><form id="wsidchk-form" style="display:none" action="" method="get"><input type="hidden" id="wsidchk" name="wsidchk"/></form><script>document.addEventListener("DOMContentLoaded",()=>{document.getElementById("wsidchk").value=3;document.getElementById("wsidchk-form").submit()})</script>', body: '<p>Text</p>' },
  'a bot check with a cookie': { check: '</head><body><script>document.cookie="__test=1; path=/";location.href=location.pathname+"?i=1";</script><noscript>This site requires Javascript to work</noscript>', body: '<p>Text</p>' },
  'a bot check that reloads': { check: '<title>Checking</title></head><body><div>Hold on</div><script>document.cookie="__test=1; path=/";setTimeout(function(){window.location.reload();},200)</script>', body: '<p>Text</p>' },
  'sent on by the page': { head: '<meta http-equiv="refresh" content="0; url=/plain-images/">', body: 'Moving' },
};
const slug = (name) => name.replaceAll(' ', '-');
// A small photo. More bytes are added inside it, so that browsers still read it as one.
const PHOTO = Buffer.from('/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABsSFBcUERsXFhceHBsgKEIrKCUlKFE6PTBCYFVlZF9VXVtqeJmBanGQc1tdhbWGkJ6jq62rZ4C8ybqmx5moq6T/2wBDARweHigjKE4rK06kbl1upKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKSkpKT/wAARCAAQABgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwCWiiiuY3CiiigD/9k=', 'base64');
const noise = randomBytes(400 * 1024);
function photo(size) {
  const parts = [PHOTO.subarray(0, 2)];
  for (let left = size - PHOTO.length; left > 4; ) {
    const n = Math.min(left - 4, 60000);
    parts.push(Buffer.from([0xff, 0xfe, (n + 2) >> 8, (n + 2) & 255]), noise.subarray(0, n));
    left -= n + 4;
  }
  return Buffer.concat([...parts, PHOTO.subarray(2)]);
}
const words = 'body p.photo{color:#123456;margin:0 auto}\n'.repeat(900);

function file(path, headers) {
  const phone = /Mobile/.test(headers['user-agent'] || '');
  const name = path.split('/').pop();
  if (name.startsWith('missing')) return [404, {}, ''];
  const cache = {
    'nocache.css': { 'cache-control': 'no-cache' }, 'nostore.css': { 'cache-control': 'no-store' }, 'zero.css': { 'cache-control': 'max-age=0, must-revalidate' },
    'unsaid.css': { 'last-modified': new Date(Date.now() - 864e5 * 900).toUTCString() },
    'expires.css': { expires: new Date(Date.now() + 864e5 * 400).toUTCString() }, 'expired.css': { expires: new Date(0).toUTCString() },
  }[name] || { 'cache-control': YEAR };
  if (/\.(css|js|less)$/.test(name)) {
    const type = name.endsWith('js') ? 'text/javascript' : 'text/css';
    const loads = { 'import-slow.css': '@import url(slow-3000.css);', 'two-deep.css': '@charset "utf-8"; /* Theme */ @import "import-slow.css" screen;', 'import-print.css': '@import url(slow-3000.css) print;' }[name] || '';
    const text = name.endsWith('js') ? `/*${words.replaceAll('/', '')}*/` : loads + words;
    const plain = name.startsWith('raw') || (name.startsWith('ua-') && !/Mozilla/.test(headers['user-agent'] || ''));
    if (plain) return [200, { 'content-type': type, ...cache }, text];
    return [200, { 'content-type': type, 'content-encoding': 'gzip', ...cache }, gzipSync(text)];
  }
  // Every image has its own size, so a wrong choice shows up in the bytes too.
  let size = 5000 + (name.length * 37 + name.charCodeAt(0) * 11) % 9000;
  const width = Number(/-(\d+)\.jpg$/.exec(name)?.[1] || 0);
  if (width) size = width * 150;
  if (name === 'for-phones.jpg' && !(phone && /image\/webp/.test(headers.accept || ''))) size = 390 * 1024;
  if (name === 'hidden.jpg' || name === 'wide.jpg') size = 380 * 1024;
  if (/\.(mp4|ogv)$/.test(name)) return [200, { 'content-type': 'video/mp4', ...cache }, noise];
  return [200, { 'content-type': name.endsWith('woff2') ? 'font/woff2' : 'image/jpeg', ...cache }, photo(size)];
}

function answer(request, reply) {
  const path = new URL(request.url, 'http://x').pathname;
  const name = Object.keys(PAGES).find((n) => path === `/${slug(n)}/` || path.startsWith(`/${slug(n)}/hop`));
  if (!name) {
    const [status, headers, body] = path === '/favicon.ico' ? [204, {}, ''] : file(path, request.headers);
    return void setTimeout(() => reply.writeHead(status, { ...headers, 'content-length': Buffer.byteLength(body) }).end(body), Number(/slow-(\d+)/.exec(path)?.[1] ?? 0));
  }
  let page = PAGES[name];
  if (page === 'phones') page = /Mobile/.test(request.headers['user-agent']) ? '<img src="/phone.jpg">' : '<img src="/wide.jpg">';
  if (typeof page === 'string') page = { body: page };
  const hop = Number(/hop(\d)/.exec(path)?.[1] ?? 0);
  if (hop) return void reply.writeHead(302, { location: hop > 1 ? `/${slug(name)}/hop${hop - 1}` : `/${slug(name)}/` }).end();
  if (page.cookie && !/seen=1/.test(request.headers.cookie || '')) {
    return void reply.writeHead(302, { location: request.url, 'set-cookie': 'seen=1; Path=/' }).end();
  }
  if (page.check && !/__test=1/.test(request.headers.cookie || '') && !/wsidchk=/.test(request.url)) {
    return void reply.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(`<!doctype html><html><head>${page.check}</body></html>`);
  }
  const html = `<!doctype html><html><head><meta name="viewport" content="width=device-width">${page.head || ''}<title>${name}</title></head><body>${page.body}</body></html>`;
  if (page.pieces) {
    // The first part at once, then a part every half second.
    const parts = page.pieces / 500 + 1;
    const long = Math.ceil(html.length / parts);
    reply.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
    for (let i = 0; i < parts; i++) setTimeout(() => reply[i + 1 < parts ? 'write' : 'end'](html.slice(i * long, (i + 1) * long)), i * 500);
    return;
  }
  setTimeout(() => reply.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'content-encoding': 'gzip' }).end(gzipSync(html)), page.wait || 0);
}

// ---- What Chrome does. ----

/** Opens the page twice as the phone and notes every file, then what a second visit asks for. */
async function chrome(browser, url) {
  const agent = `Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${browser.version()} Mobile Safari/537.36`;
  const context = await browser.newContext({ ...PHONE, userAgent: agent });
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send('Network.enable');
  const files = new Map();
  let html = '';
  let redirects = 0;
  let pages = 0;
  const seen = new Map();
  let again = new Map();
  let second = false;
  cdp.on('Network.requestWillBeSent', (e) => {
    const from = e.initiator;
    if (!second && e.redirectResponse && e.type === 'Document' && e.documentURL === e.request.url) redirects += 1;
    // A page's own tags have the page as their origin. Styles and scripts that load more don't.
    const direct = from.type === 'parser' && (from.url || '').split('#')[0].split('?')[0] === page.url().split('#')[0].split('?')[0];
    seen.set(e.requestId, { url: e.request.url.split('#')[0], type: e.type, direct, frame: e.frameId, early: from.type === 'preload' || e.request.isLinkPreload });
  });
  cdp.on('Network.responseReceived', (e) => {
    const s = seen.get(e.requestId);
    if (!s) return;
    if (!second && e.type === 'Document' && e.response.status === 200) pages += 1;
    const h = Object.fromEntries(Object.entries(e.response.headers).map(([k, v]) => [k.toLowerCase(), v]));
    Object.assign(s, { status: e.response.status, kept: e.response.fromDiskCache || e.response.fromPrefetchCache || seen.get(e.requestId).memory, headers: h });
    if (second) again.set(s.url, s);
    else if (!files.has(s.url)) files.set(s.url, s);
  });
  cdp.on('Network.requestServedFromCache', (e) => { const s = seen.get(e.requestId); if (s) s.memory = true; });
  cdp.on('Network.loadingFinished', (e) => { const s = seen.get(e.requestId); if (s) s.wire = e.encodedDataLength; });
  await page.goto(url, { waitUntil: 'load', timeout: 60000 });
  html = await (await page.context().request.get(page.url(), { headers: { 'user-agent': agent } })).text().catch(() => '');
  await page.waitForTimeout(300);
  await page.waitForLoadState('load');
  // Scroll through the page, so that late images load.
  await page.evaluate(async () => {
    for (let y = 0; y < Math.min(document.documentElement.scrollHeight, 40000); y += 400) {
      scrollTo(0, y);
      await new Promise((r) => setTimeout(r, 60));
    }
  });
  await page.waitForTimeout(900);
  const told = await page.evaluate((html) => {
    const base = document.querySelector('base')?.href || location.href;
    const source = new DOMParser().parseFromString(html, 'text/html');
    const head = source.head;
    // Files in the body that come before the first words or picture. Chrome doesn't label these.
    const early = [];
    const walk = document.createTreeWalker(source.body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, (n) => (/^(noscript|template|style)$/i.test(n.nodeName) || n.style?.visibility === 'hidden' || parseInt(n.style?.left, 10) < -999 || n.matches?.('.screen-reader-text, .skip-link') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT));
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (n.nodeType === 3 ? n.data.trim() && n.parentNode.nodeName !== 'SCRIPT' : /^(img|svg|video|canvas|input|button)$/i.test(n.nodeName)) break;
      if (n.nodeType === 1 && n.matches('script[src]:not([async],[defer],[type=module]), link[rel~=stylesheet]:not([media=print])')) early.push(new URL(n.getAttribute('src') || n.getAttribute('href'), base).href);
    }
    const nav = performance.getEntriesByType('navigation')[0];
    return {
      url: location.href,
      wait: nav.responseStart - nav.startTime,
      paint: performance.getEntriesByName('first-contentful-paint')[0]?.startTime,
      arrival: nav.responseEnd - nav.startTime,
      files: performance.getEntriesByType('resource').map((r) => ({ url: r.name, bytes: r.encodedBodySize, full: r.decodedBodySize, blocking: r.renderBlockingStatus, by: r.initiatorType })),
      early,
      holding: [...head.querySelectorAll('script[src]:not([async],[defer],[type=module]), link[rel~=stylesheet]')].map((e) => new URL(e.getAttribute('src') || e.getAttribute('href'), base).href),
    };
  }, html);
  for (const r of told.files) {
    const s = files.get(r.url.split('#')[0]);
    if (s && s.bytes === undefined) Object.assign(s, { bytes: r.bytes, full: r.full, blocking: r.blocking === 'blocking', by: r.by });
  }
  second = true;
  await page.goto('about:blank');
  await page.goto(told.url, { waitUntil: 'load', timeout: 60000 }).catch(() => {});
  await page.waitForTimeout(500);
  const main = files.get(told.url.split('#')[0]);
  await context.close();
  const moved = [...files.values()].filter((f) => f.type === 'Document' && f.status === 200).length > 1;
  for (const f of files.values()) f.bytes ||= f.wire;
  return { ...told, html, redirects, pages, page: main, files, again, moved };
}

function audit(url) {
  const out = mkdtempSync(join(tmpdir(), 'ewp-browser-'));
  const local = /^http:\/\/127\./.test(url) ? ['--allow-private'] : [];
  return new Promise((done) => {
    execFile(PROGRAM, ['audit', url, ...local, '--no-questions', '--no-google', '--no-open', '--out', join(out, 'a')], (error, stdout, stderr) => {
      try {
        const all = JSON.parse(readFileSync(join(out, 'a/audit.json'), 'utf8'));
        const page = all.facts.pages[0];
        done({ all, visit: page.visit, fact: (k) => page.facts.facts[k]?.value, row: (id) => all.results.find((r) => r.id === id) });
      } catch {
        done({ failed: `${stdout}\n${stderr}` });
      } finally {
        rmSync(out, { recursive: true, force: true });
      }
    });
  });
}

// ---- The comparison. ----

const nameOf = (url) => decodeURIComponent(new URL(url).pathname.split('/').pop());
const near = (a, b, share, slack) => Math.abs(a - b) <= Math.max(b * share, slack);

/** Returns what the audit says wrongly, and what it leaves open. */
function compare(a, c, real) {
  const wrong = [];
  const open = [];
  if (a.failed) return { wrong: [`no audit: ${a.failed.trim()}`], open };
  if (/only sends visitors on/.test(a.visit.why)) return { wrong: c.moved ? [] : ['says the page sends people on, but Chrome stays'], open };
  if (!c.page || c.page.status !== 200) return { wrong: ["Chrome didn't open the page, so nothing was compared"], open };
  if (a.visit.result === 'blocked' && !real) return { wrong: c.pages > 1 ? [] : ['calls a page blocked that Chrome opens at once'], open, visit: 'blocked, and Chrome needs a second page too' };
  if (!real && c.pages > 1) return { wrong: ['takes the first answer for the page, but Chrome is sent on'], open };
  if (a.visit.result !== 'loaded') return { wrong, open, visit: `${a.visit.result}: ${a.visit.why ?? JSON.stringify(a.visit)}` };
  const listed = a.fact('page.files').slice(1);
  const got = [...c.files.values()].filter((f) => (f.status === 200 || f.status === 206) && f.url !== c.url);
  const missing = [...c.files.values()].filter((f) => f.status === 404 || f.status === 410);
  const find = (x) => got.filter((g) => nameOf(g.url) === x.name || (x.name.endsWith('…') && nameOf(g.url).startsWith(x.name.slice(0, -1))) || (x.url && x.url === g.url));
  // A file that the audit is sure of must be one Chrome downloads, at the same size.
  for (const x of listed) {
    const hits = find(x);
    if (!hits.length) (x.unsure ? open : wrong).push(`counts ${x.name}, which Chrome doesn't download`);
    else if (!hits.some((h) => !h.bytes || near(x.bytes, h.bytes, 0.03, 900))) (x.unsure ? open : wrong).push(`${x.name} is ${x.bytes} bytes, but ${hits.map((h) => h.bytes)} in Chrome`);
  }
  // A file that the page's own tags name and Chrome downloads must be counted. The report says
  // that files loaded by styles aren't, which is how most fonts load.
  const kinds = { Script: 'script', Stylesheet: 'style', Image: 'image', Font: 'font', Media: 'video' };
  const unsure = listed.some((x) => x.unsure);
  const wanted = (g) => g.direct || g.early || (g.type === 'Media' && /<video[^>]*autoplay/.test(c.html)) || (!real && g.type === 'Image');
  for (const g of got.filter((g) => kinds[g.type] && (g.type === 'Font' ? g.early : wanted(g)) && !g.url.startsWith('data:') && c.html.includes(nameOf(g.url)))) {
    if (!listed.some((x) => find(x).includes(g))) (g.type === 'Image' && unsure ? open : wrong).push(`misses ${nameOf(g.url)} (${g.type.toLowerCase()}, ${g.bytes} bytes)`);
  }
  // Nothing may be called large that Chrome gets small.
  const large = got.filter((g) => g.type === 'Image' && g.direct && g.bytes > LARGE).length;
  const said = listed.filter((x) => x.kind === 'image' && !x.unsure && x.bytes > LARGE).length;
  if (said > large) wrong.push(`calls ${said} images large, Chrome gets ${large}`);
  if (a.row('images').status === 'good' && large) wrong.push(`says no image is large, Chrome gets ${large}`);
  // Files that hold the page up.
  for (const [type, fact] of [['Script', 'page.blocking_scripts'], ['Stylesheet', 'page.blocking_styles']]) {
    // Chrome also puts this label on files that are only fetched early, which hold nothing up
    // unless a tag in the head uses them too.
    // A file that isn't there holds the page up too, until the server has said so.
    // A style loaded by one in the page is counted. One loaded by a file isn't.
    const holds = (g) => c.early.includes(g.url) || (g.blocking && (g.by !== 'css' || c.html.includes(nameOf(g.url))) && (!g.early || c.holding.includes(g.url)));
    const n = [...got, ...missing].filter((g) => g.type === type && holds(g)).length;
    if (a.fact(fact) !== n) wrong.push(`${fact} is ${a.fact(fact)}, but ${n} in Chrome`);
  }
  // When something first shows. Only a file that holds the page up may be blamed for a late start.
  const held = a.fact('page.slow_blocking_file');
  const blamed = a.all.diagnosis.kind === 'held_up';
  const first = held && a.fact('page.wait_ms') + held.ms;
  if (blamed && !(c.paint > (real ? 1200 : 1800))) wrong.push(`blames ${held.name}, but Chrome shows something after ${Math.round(c.paint)} ms`);
  if (!real && blamed && !near(first, c.paint, 0.25, 300)) wrong.push(`something shows after ${Math.round(first)} ms, but ${Math.round(c.paint)} in Chrome`);
  if (!real && !blamed && c.wait <= 800 && c.paint > 1800) wrong.push(`Chrome shows nothing for ${Math.round(c.paint)} ms, and the cause is ${a.all.diagnosis.kind}`);
  // Files that aren't there.
  const lost = a.fact('page.missing_files').map((f) => f.name);
  for (const name of lost) if (!missing.some((g) => nameOf(g.url) === name)) (real ? open : wrong).push(`calls ${name} missing, but Chrome doesn't`);
  for (const g of missing.filter((g) => g.direct && c.html.includes(nameOf(g.url)))) if (!lost.includes(nameOf(g.url))) wrong.push(`doesn't say that ${nameOf(g.url)} is missing`);
  // Compression, and how long files are kept.
  for (const x of listed) {
    for (const g of find(x).slice(0, 1)) {
      if (x.could_save && g.headers['content-encoding']) wrong.push(`${x.name} is called uncompressed`);
      const later = c.again.get(g.url);
      if (!later) continue;
      if (x.keep_seconds > 3600 && !later.kept) wrong.push(`${x.name} is called kept, but Chrome asks again`);
      if (x.keep_seconds === 0 && later.kept) wrong.push(`${x.name} is called not kept, but Chrome keeps it`);
    }
  }
  if (a.fact('page.redirects') !== c.redirects) wrong.push(`${a.fact('page.redirects')} redirects, but ${c.redirects} in Chrome`);
  if (!real && !near(a.fact('page.wait_ms'), c.wait, 0.25, 120)) wrong.push(`the wait is ${a.fact('page.wait_ms')} ms, but ${Math.round(c.wait)} in Chrome`);
  const late = a.fact('page.timing').samples.map((s) => s.redirect_ms + s.connect_ms + s.server_ms + s.body_ms).sort((x, y) => x - y);
  const arrival = late[Math.floor(late.length / 2)];
  if (!real && !near(arrival, c.arrival, 0.25, 120)) wrong.push(`the page has arrived after ${Math.round(arrival)} ms, but ${Math.round(c.arrival)} in Chrome`);
  if ((a.all.diagnosis.kind === 'slow_to_arrive') !== (c.wait <= 800 && c.arrival > 1800) && !real) wrong.push(`the cause is ${a.all.diagnosis.kind}`);
  const total = got.filter((g) => kinds[g.type]).reduce((n, g) => n + (g.bytes || 0), c.page?.wire || 0);
  return { wrong, open, sizes: `${Math.round(a.fact('page.bytes') / 1024)} KB, Chrome ${Math.round(total / 1024)} KB with everything that loads later; wait ${a.fact('page.wait_ms')} ms, Chrome ${Math.round(c.wait)} ms; on screen in Chrome after ${Math.round(c.paint)} ms; all of it after ${Math.round(arrival)} ms, Chrome ${Math.round(c.arrival)} ms` };
}

const only = process.argv[2] === '--only' ? process.argv[3] : '';
const addresses = only ? [] : process.argv.slice(2);
const proxy = addresses.length && process.env.EVERYTHINGWP_PROXY ? { server: process.env.EVERYTHINGWP_PROXY } : undefined;
const browser = await chromium.launch({ executablePath: process.env.CHROME || undefined, proxy });
const server = createServer(answer).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const home = `http://127.0.0.1:${server.address().port}`;
let bad = 0;
const jobs = addresses.length ? addresses.map((u) => [u, u, true]) : Object.entries(PAGES).filter(([n]) => n.includes(only)).map(([n, p]) => [n, `${home}/${slug(n)}/${p.redirects ? `hop${p.redirects}` : ''}`, false]);
// A few pages at a time. More would make the times on this computer unreliable.
const queue = [...jobs];
const worker = async () => {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const [name, url, real] = job;
    const a = await audit(url);
    const c = await chrome(browser, url);
    const r = compare(a, c, real);
    bad += r.wrong.length > 0;
    const lines = [`${r.wrong.length ? 'BAD ' : 'ok  '} ${name} ${real || r.visit ? `(${r.visit || r.sizes})` : ''}`];
    lines.push(...r.wrong.map((w) => `       wrong: ${w}`), ...(real ? r.open.map((w) => `       left open: ${w}`) : []));
    console.log(lines.join('\n'));
  }
};
await Promise.all(Array.from({ length: 3 }, worker));
await browser.close();
server.close();
console.log(bad ? `${bad} of ${jobs.length} pages differ from Chrome.` : `All ${jobs.length} pages agree with Chrome.`);
process.exit(bad ? 1 : 0);
