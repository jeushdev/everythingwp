// Signs in to a practice site and saves what a person would save from Site Health.
// node save-site-health.mjs http://127.0.0.1:8082 out-folder
import { chromium } from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';
const [base, out] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME || undefined });
const page = await browser.newPage();
await page.goto(`${base}/wp-login.php`);
await page.fill('#user_login', 'practice');
await page.fill('#user_pass', 'practice-only');
await page.click('#wp-submit');
await page.waitForURL(/wp-admin/);
await page.goto(`${base}/wp-admin/site-health.php`);
writeFileSync(`${out}/status-source.html`, await (await page.request.get(`${base}/wp-admin/site-health.php`)).text());
await page.waitForFunction(() => !document.querySelector('.site-health-progress-wrapper.loading'), null, { timeout: 60000 }).catch(() => {});
await page.waitForTimeout(1500);
writeFileSync(`${out}/status-saved.html`, await page.evaluate(() => '<!DOCTYPE html>\n' + document.documentElement.outerHTML));
const cdp = await page.context().newCDPSession(page);
writeFileSync(`${out}/status-saved.mhtml`, (await cdp.send('Page.captureSnapshot', { format: 'mhtml' })).data);
await page.goto(`${base}/wp-admin/site-health.php?tab=debug`);
const early = await page.getAttribute('.copy-button', 'data-clipboard-text');
writeFileSync(`${out}/info-early.txt`, early);
await page.waitForFunction(() => !/loading\.\.\./.test(document.querySelector('.copy-button').dataset.clipboardText), null, { timeout: 60000 }).catch(() => {});
writeFileSync(`${out}/info.txt`, await page.getAttribute('.copy-button', 'data-clipboard-text'));
await browser.close();
