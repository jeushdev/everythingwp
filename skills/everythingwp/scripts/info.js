// Run on Tools > Site Health > Info (wp-admin/site-health.php?tab=debug). It saves the text
// behind the page's own copy button as a file, and changes nothing. It returns one short line,
// so the text itself never enters the chat. The first line of the file names the site, because
// WordPress leaves that out.
(async () => {
  const button = document.querySelector('.copy-button[data-clipboard-text]');
  if (!button) return 'Not the Site Health Info page. Open wp-admin/site-health.php?tab=debug while signed in.';
  const text = () => button.dataset.clipboardText;
  for (let i = 0; i < 60 && /loading\.\.\./.test(text()); i++) await new Promise((r) => setTimeout(r, 500));
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([`everythingwp-site: ${location.hostname}\n`, text()], { type: 'text/plain' }));
  link.download = `everythingwp-info-${location.hostname}.txt`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  return `Saved ${link.download} in the browser's downloads folder.`;
})()
