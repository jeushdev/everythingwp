// Run on Tools > Site Health (wp-admin/site-health.php). It returns a short list of fixed
// test names and their results, and changes nothing. It leaves out WordPress's security codes.
(async () => {
  const data = window.SiteHealth && window.SiteHealth.site_status;
  if (!data) return 'Not the Site Health Status page. Open wp-admin/site-health.php while signed in.';
  const waiting = () => document.querySelector('.site-health-progress-wrapper.loading');
  for (let i = 0; i < 60 && waiting(); i++) await new Promise((r) => setTimeout(r, 500));
  const words = ['good', 'recommended', 'critical'];
  const tests = {};
  let autoload = '';
  for (const t of Object.values(data.direct || {})) {
    if (/^[a-z_]{1,60}$/.test(t.test) && words.includes(t.status)) tests[t.test] = t.status;
    if (t.test === 'autoloaded_options') {
      const size = /(\d[\d.,]*)[\s\u00a0\u202f]*([KMG]B|[KMG]o)\b/i.exec(String(t.description).replace(/&nbsp;/g, ' '));
      if (size) autoload = `${size[1]} ${size[2]}`;
    }
  }
  for (const word of words) {
    for (const p of document.querySelectorAll(`#health-check-issues-${word} [id^="health-check-accordion-block-"]`)) {
      const name = p.id.replace('health-check-accordion-block-', '');
      if (/^[a-z_]{1,60}$/.test(name) && !tests[name]) tests[name] = word;
    }
  }
  const used = ['wordpress_version', 'plugin_version', 'theme_version', 'is_in_debug_mode', 'scheduled_events',
    'autoloaded_options', 'persistent_object_cache', 'available_updates_disk_space', 'page_cache', 'opcode_cache',
    'https_status', 'insecure_registration', 'background_updates'];
  const kept = Object.fromEntries(used.filter((n) => tests[n]).map((n) => [n, tests[n]]));
  return JSON.stringify({ host: location.hostname, autoload, tests: kept });
})()
