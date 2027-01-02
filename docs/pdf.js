// Turns the plain page pandoc makes from handbuch.md into the printed handbook. Called with the page
// numbers of the headings, which are known only after a first run without them.
(numbers) => {
  const icons = '../package/solidcraft-cnc/icons/';
  const make = (tag, cls, html) => { const e = document.createElement(tag); if (cls) e.className = cls; if (html) e.innerHTML = html; return e; };
  const img = name => `<img src="${icons}${name}.svg" alt="">`;
  const file = f => f.querySelector('img').getAttribute('src').split('/').pop().replace(/\.\w+$/, '');
  const title = document.querySelector('h1.title').textContent, subtitle = document.querySelector('p.subtitle').textContent;
  document.querySelector('header').remove();
  document.querySelector('#TOC')?.remove();

  const text = make('main'); text.id = 'text';
  text.append(...document.body.childNodes); document.body.append(text);

  // Chapters: each starts a page, but the short ones follow the one before.
  const follows = ['Grenzen'], icon = {
    'Teil fräsen': 'part', 'Ansehen': 'simulate', 'Programm speichern': 'post', 'Meine Fräser': 'tools', 'Meine Maschine': 'machine',
    'Rohteil und Nullpunkt': 'setup', 'Oberfläche fräsen': 'face', 'Tasche fräsen': 'pocket', 'Ausschneiden': 'contour', 'Kante anfasen': 'chamfer', 'Grat- und T-Nut': 'undercut',
    'Löcher bohren': 'drill', 'Form grob fräsen': 'rough', 'Form fein fräsen': 'parallel', 'Reste fräsen': 'finish', 'Fräser tauschen': 'assign', 'Fräser anlegen': 'tool' };
  const chapters = [], css = [];
  let section = make('section'), page = 'start';
  const nodes = [...text.childNodes]; text.append(section);
  const start = section;
  for (const n of nodes) {
    if (n.tagName === 'H2') { section = make('section'); text.append(section); }
    section.append(n);
  }
  const quote = s => '"' + s.replace(/["\\]/g, '\\$&') + '"';
  const named = (name, head) => css.push(`@page ${name} { @top-left { content: ${quote(title)}; font: 500 8pt Inter, Arial, sans-serif; color: #8494a5 }
    @top-right { content: ${quote(head)}; font: 500 8pt Inter, Arial, sans-serif; color: #8494a5 }
    @bottom-right { content: counter(page); font: 600 9pt Inter, Arial, sans-serif; color: #1f6fb2 } }`);
  const heading = h => { const m = h.textContent.match(/^([\d.]+) (.*)$/s); return m ? [m[1], m[2].replace(/\s+/g, ' ')] : ['', h.textContent]; };
  for (const s of text.children) {
    const h = s.querySelector('h2');
    if (h) {
      const [no, name] = heading(h);
      if (follows.includes(name)) s.className = 'follows'; else { page = 'chapter' + no; named(page, name); }
      const c = { no, name, id: h.id, sub: [] }; chapters.push(c);
      h.innerHTML = `<span class="no">${no}</span><span>${name}</span>` + (icon[name] ? img(icon[name]) : '');
      for (const t of s.querySelectorAll('h3')) {
        const [n, label] = heading(t); c.sub.push({ no: n, name: label, id: t.id });
        t.innerHTML = (icon[label] ? img(icon[label]) : '') + (n ? `<span class="no">${n}</span>` : '') + `<span>${label}</span>`;
      }
    } else named(page, 'Überblick');
    s.style.page = page;
  }

  // Tables: drop pandoc's equal column widths; the ones with a picture in each cell become figures.
  for (const t of text.querySelectorAll('table')) {
    t.querySelector('colgroup')?.remove();
    for (const c of t.querySelectorAll('[style]')) c.removeAttribute('style');
    const rows = [...t.rows], head = [...rows[0].cells];
    if (head.some(c => c.querySelector('img'))) {
      const flow = make('div', 'flow');
      head.forEach((c, i) => { const d = make('div'); d.innerHTML = c.innerHTML + rows.slice(1).map(r => r.cells[i].innerHTML).join(' '); flow.append(d); });
      t.replaceWith(flow);
    } else if (rows[1].cells[0].querySelector('img') && rows[1].cells[1].querySelector('img')) {
      const pair = make('div', 'pair');
      head.forEach((c, i) => {
        const f = make('figure', '', `<h4>${c.innerHTML}</h4>${rows[1].cells[i].innerHTML}`);
        if (rows[2]) f.append(make('figcaption', '', rows[2].cells[i].innerHTML));
        pair.append(f);
      });
      t.replaceWith(pair);
    } else if (rows[1].cells[0].querySelector('img')) t.classList.add('icons');
    if (t.isConnected && rows.length < 10) t.classList.add('whole');
    if (t.isConnected && !t.classList.contains('icons') && Math.max(...rows.map(r => r.cells[0].textContent.length)) < 34 && rows[0].cells.length < 4) t.classList.add('keep');
  }

  // What a text announces stays with it.
  for (const p of text.querySelectorAll('p')) if (/:$/.test(p.textContent.trim())) p.classList.add('leads');

  // Pictures: dialogs and small drawings stand beside the text they belong to.
  const beside = { 'gui-teil': ['62mm', 'after', 3], 'gui-simulation': ['62mm', 'after', 2], 'gui-maschine': ['62mm', 'after'], 'gui-operation': ['62mm', 'after', 1], 'gui-browser': ['58mm', 'after', 1], 'gui-post': ['62mm', 'after', 2],
    'gui-werkzeug': ['54mm', 'both'], 'kontur': ['72mm', 'after', 1], 'setup': ['72mm', 'after', 1], 'planen': ['72mm', 'both'], 'fase': ['62mm', 'after', 1], 'bohren': ['62mm', 'after', 1], 'parallel': ['62mm', 'after', 1] };
  for (const f of text.querySelectorAll('figure')) {
    if (!f.querySelector('img') || f.closest('.pair')) continue;
    const n = file(f), high = { freifraesen: 46, gratnut: 58, gratleiste: 52, ecken: 54, anfahrt: 62, rest: 52, werkzeugmasse: 62 }[n];
    if (high) f.querySelector('img').style.maxHeight = high + 'mm';
    if (n === 'gui-band') f.style.width = '84mm';
    if (/^gui-(start|band|werkzeuge|profi)$/.test(n)) f.classList.add('window'); else if (n.startsWith('gui-')) f.classList.add('dialog');
    const how = beside[n]; if (!how) continue;
    const stop = e => !e || /^(H2|H3|FIGURE|PRE)$/.test(e.tagName) || e.className === 'side' || e.className === 'pair';
    const words = make('div'), side = make('div', 'side'); side.style.setProperty('--w', how[0]);
    const before = [], after = [];
    if (how[1] === 'both') for (let e = f.previousElementSibling; !stop(e); e = e.previousElementSibling) before.unshift(e);
    for (let e = f.nextElementSibling; !stop(e) && after.length < (how[2] ?? 99); e = e.nextElementSibling) after.push(e);
    f.before(side); if (side.previousElementSibling?.tagName === 'P') side.previousElementSibling.classList.add('leads'); words.append(...before, ...after); side.append(words, f);
  }

  // Colours: the legend of the preview and the G-code.
  const colour = { blau: '#1757d1', rot: '#c8242c', gelb: '#e0b400' };
  for (const b of text.querySelectorAll('p strong')) if (colour[b.textContent]) b.prepend(Object.assign(make('span', 'dot'), { style: `background:${colour[b.textContent]}` }));
  for (const c of text.querySelectorAll('pre code')) c.innerHTML = c.textContent.replace(/&/g, '&amp;').replace(/</g, '&lt;')
    .replace(/\([^)\n]*\)|\bG0\d\b|\bM0\d\b/g, x => `<span class="${x[0] === '(' ? 'c' : x[0].toLowerCase()}">${x}</span>`);

  const cover = make('div', '', `<div class="top"><p class="kind">Handbuch</p><h1>${title.replace(' für ', '<br>für ')}</h1><p class="sub">${subtitle.replace(/^Handbuch zu /, '')}</p></div>
    <img class="model" src="bilder/titel.png" alt=""><div class="icons">` + [['part', 'Teil fräsen'], ['simulate', 'Ansehen'], ['post', 'Programm speichern']]
      .map(([i, l]) => `<div>${img(i)}${l}</div>`).join('') + '</div>');
  cover.id = 'cover';
  const entry = x => `<a href="#${x.id}"><b>${x.no}</b><span>${x.name}</span><i></i><span>${numbers[x.id] ?? ''}</span></a>`;
  const contents = make('nav', '', '<h2>Inhalt</h2><ol>' + chapters.map(c => `<li class="chapter">${entry(c)}` + (c.sub.length ? `<ol>${c.sub.map(x => `<li>${entry(x)}</li>`).join('')}</ol>` : '') + '</li>').join('') + '</ol>');
  contents.id = 'contents';
  document.body.prepend(cover, contents);
  named('contents', 'Inhalt');
  document.head.append(make('style', '', css.join('\n')));
  return chapters.flatMap(c => [c, ...c.sub]).map(x => ({ id: x.id, no: x.no, name: x.name }));
}
