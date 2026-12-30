// Writes the drawings the two apps carry, the same text in both. With --check it only compares.
const fs = require('fs'), path = require('path'), { all } = require('./festivals');
const names = { '12月31日': '12 月 31 日' };
// A line per layer: color, width of the line (0 is a filled shape), path. The first drawing of a day stands on top of the ring,
// the others take turns around it.
const text = Object.entries(all).map(([name, [crown, charms]]) =>
  `@${names[name] ?? name}\n` + [crown, ...charms].map(layers => '-\n' + layers.map(([color, width, d]) => {
    const hex = color.slice(1), full = hex.length == 3 ? [...hex].map(c => c + c).join('') : hex;
    return `${full.toLowerCase()} ${width} ${d.replace(/-?\d*\.?\d+/g, n => String(+(+n).toFixed(2) + 0))}\n`;
  }).join('')).join('')).join('');
const files = {
  '../../windows/src/drawings.txt': text,
  '../../macos/Drawings.swift': `/// What a festival puts on and around the ring. Written by docs/art/build.js, and the same as windows/src/drawings.txt.\nlet drawingText = """\n${text}"""\n`,
};
for (const [file, content] of Object.entries(files)) {
  const at = path.join(__dirname, file);
  if (!process.argv.includes('--check')) fs.writeFileSync(at, content);
  else if (!fs.existsSync(at) || fs.readFileSync(at, 'utf8').replace(/\r\n/g, '\n') !== content) { console.error(`${file} is out of date: node docs/art/build.js`); process.exitCode = 1; }
}
