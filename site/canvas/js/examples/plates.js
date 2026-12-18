// Original spot illustrations. These enter the document as ordinary, portable
// image sources. Only the artwork below is interpolated, never document data.
const repeat = (count, draw) => Array.from({ length: count }, (_, i) => draw(i)).join("");
const plate = (paper, art, width = 720, height = 336) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">
    <path fill="${paper}" d="M0 0h${width}v${height}H0z"/>${art}</svg>`;
  return "data:image/svg+xml," + encodeURIComponent(svg.replace(/>\s+</g, "><"));
};

export const ferry = plate("#b4dfec", `
  <circle cx="550" cy="127" r="95" fill="#ffd561"/>
  <path fill="#f3fbfa" d="M32 80h189l-34-11h-61l-19-9H54zm293 25h92l-32-8h-45z"/>
  <path fill="#558b9d" d="M0 161l78-20 99 23 128 11 89-11 45 8 82-6 146-24 53 7v55H0z"/>
  <path fill="#075a76" d="M0 184h720v152H0z"/>
  <path fill="#fdf0be" d="M450 184h183l-38 7h-64l-16 5h72l-4 4h-63l-31 6h80l-14 5h-84l-44 7 11 5h81l28 6h-89l-70-11 72-20h43z"/>
  <g stroke="#d4f7fc" fill="none">
    ${repeat(27, i => `<path d="M${(i * 197) % 720} ${210 + (i * 53) % 119}h${25 + (i * 31) % 73}" stroke-width="${i % 3 + 1}"/>`)}
  </g>
  <path fill="#fcf5e5" d="M0 254l310-6 120 22-140 2-9-6-222-4 155-4z"/>
  <g fill="#09374a">
    <path d="M224 227h370l-44 36H261zm77-42v-42h34v42zm119-62h5V65h-5z"/>
    <path fill="#ef5132" d="M301 153h34v16h-34zm122-84 34 9-34 7zM247 243h327l-24 21H261z"/>
    <path fill="#fffdf3" d="M256 184h259l19 43H256zm98 0v-34h25v-26h104l11 26h-13v34z"/>
    <path d="M385 131h21v12h-21zm27 0h21v12h-21zm27 0h21v12h-21zm27 0h13l6 12h-19z"/>
    ${repeat(10, i => `<rect x="${269 + i * 25}" y="198" width="17" height="14" rx="2"/>`)}
    <path d="M362 160h108v13H362zM392 87h57v4h-57zm25 14h12v22h-12z"/>
  </g>
  <path d="M590 76q12-8 22 3 6-14 21-14m-39 40q9-7 16 1 4-10 15-10" fill="none" stroke="#09374a" stroke-width="4"/>
`);

export const repair = plate("#cddf9c", `
  <g transform="translate(189 -67) rotate(12 166 232)">
    <path fill="#203d36" d="M111 24h132l22 48 84 46 102 303-91 21-56-153 12 193H38l10-193-57 153-90-21L3 118l85-46z"/>
    <path fill="#346a56" d="M106 68l70 74 71-74 71 52-17 305H52L37 120z"/>
    <path fill="#0d312b" d="M104 71l18-30h108l18 30-73 70zM38 118l122 44v56H44zm279 0-122 44v56h116z"/>
    <path fill="none" stroke="#ecf1c8" stroke-dasharray="6 6" stroke-width="2"
      d="M51 112l14 331M303 112l-14 331M47 211h114m31 0h116M86 350l58-74m63 0 58 74"/>
    <path stroke="#e6efb8" stroke-width="9" d="M176 139v341"/>
    <path stroke="#16382e" stroke-width="3" stroke-dasharray="3 4" d="M176 139v341"/>
    <path fill="#f4b044" d="M164 147h25v46h-25z"/>
    <g transform="rotate(-18 260 264)">
      <rect x="208" y="214" width="102" height="104" fill="#f49543"/>
      ${repeat(10, i => `<path d="M214 ${223 + 9 * i}h91" fill="none" stroke="#623f20" stroke-width="2" stroke-dasharray="6 5"/>`)}
    </g>
  </g>
  <path d="M455 188C641 205 692 32 579 61C484 89 604 223 740 192" fill="none" stroke="#fffcdd" stroke-width="5"/>
  <path fill="#122d26" d="M531 111l-94 121 103-114c9-11 0-17-9-7z"/>
  <path stroke="#fffcdd" stroke-linecap="round" stroke-width="4" d="M526 124l9-10"/>
`);

export const covers = plate("#e4dfea", `
  <g transform="translate(100 -14) rotate(-13 126 186)">
    <path fill="#25215d" d="M0 0h254v364H0z"/>
    ${repeat(14, i => `<ellipse cx="127" cy="199" rx="${111 - 5 * i}" ry="${117 - 8 * i}" transform="rotate(${i * 11} 127 199)" stroke="#d9ceff" stroke-width="2.3" fill="none"/>`)}
    <path stroke="#d9ceff" d="M20 31h58m-58 9h43m107-9h65M20 340h33" stroke-width="4"/>
  </g>
  <g transform="translate(364 -7) rotate(12 126 186)">
    <path fill="#ffb448" d="M0 0h254v364H0z"/>
    <circle cx="147" cy="171" r="94" fill="#ef472b"/>
    <path fill="#ffeac2" d="M0 194l73 14 181-34v190H0z"/>
    ${repeat(10, i => `<path d="M0 ${221 + 16 * i}l73 14 181-34" stroke="#f47e28" stroke-width="${10 - i}" fill="none"/>`)}
    <path stroke="#452214" d="M20 31h58m-58 9h43m107-9h65M20 340h33" stroke-width="4"/>
  </g>
`);

export const waves = plate("#132644", `
  <path stroke="#26436a" fill="none" d="${repeat(15, i => `M${i * 48} 0v336`)}${repeat(7, i => `M0 ${i * 48 + 24}h720`)}"/>
  <g fill="none" stroke-width="2.6">
    ${repeat(24, i => {
      const base = 136 + i * 3;
      const shift = (i - 12) * 4;
      return `<path stroke="${i < 12 ? "#8debd9" : "#ffae91"}" d="M-120 ${base}q${60 + shift} -185 120 0${repeat(7, () => "t120 0")}"/>`;
    })}
  </g>
`);

export const studio = plate("#ed5b43", `
  <path fill="#46212d" d="M0 239h720v97H0z"/>
  <path fill="#2b202c" d="M81 0h251v336H81z"/>
  ${repeat(6, i => `<path fill="#ffa277" d="M91 ${i * 65 - 14}h16v30H91zm215 0h16v30h-16z"/>`)}
  <path fill="#fcdfb6" d="M119 60h174v210H119zm0-60h174v46H119zm0 283h174v53H119z"/>
  <circle cx="206" cy="165" r="67" stroke="#282330" stroke-width="3" fill="none"/>
  <path fill="#df6143" d="M206 165V60h87v37z"/>
  <path stroke="#282330" d="M206 60v210m-87-105h174"/>
  <path fill="#282330" fill-rule="evenodd" d="M201 121h12v54h13v13h-13v18h-14v-18h-33v-13zm-1 22-19 32h19z"/>
  <rect x="374" y="58" width="405" height="199" rx="11" fill="#24222c"/>
  <g stroke="#ffcd9c" stroke-width="5" stroke-linecap="round">
    ${repeat(49, i => {
      const h = Math.round(4 + 75 * Math.abs(Math.sin(.17 * i) * Math.sin(.47 * i)));
      return `<path d="M${399 + 8 * i} ${159 - h}v${2 * h}"/>`;
    })}
  </g>
  <path fill="#f04f32" d="M566 58h4v196h-4zM555 58h26l-13 13z"/>
`);

// Four views of a causeway. The bend in the road and the striped posts recur
// in the flood scene, when only the tips of the posts are left.
const water = (hue, line) => `
  <path fill="${hue}" d="M0 170h1200v230H0z"/>
  <path stroke="${line}" stroke-width="2" opacity=".55" fill="none" d="${repeat(88, i =>
    `M${(i * 197) % 1200} ${177 + (i * 61) % 227}h${7 + (i * 11) % 96}`)}"/>`;

const island = `
  <path fill="#213157" d="M0 175V90l67 21 82-2 86 43 112 8 54 18z"/>
  <path fill="#4a5374" d="M0 120l74 22 84 1 43 18 105 3 58 13H0z"/>
  <path fill="#faf0d3" d="M85 120V80l24-21 25 21v40zm76 18v-29l20-18 17 18v29z"/>
  <path fill="#ce5537" d="M104 59h60l27 21h-57zm76 32h53l23 18h-58z"/>
  <path fill="#192643" d="M134 80h57v40h-57zm64 29h58v29h-58zm-96-13h12v24h-12zm74 21h8v8h-8zM275 146l12-82 14 82zM48 119L34 97l16-78 18 84-10 17z"/>`;

const posts = (depth) => [[323,185,10],[380,190,13],[430,198,16],[484,209,22],[555,227,29],
  [632,251,43],[722,293,62],[826,363,96]].map(([x,y,h]) => {
    const w = Math.round(h / 10) + 1;
    return `<path fill="#202c4c" d="M${x} ${y - h}h${w}v${Math.round(h * depth)}h-${w}z"/>
      <path stroke="#fef4d4" stroke-width="${w}" d="M${x + w / 2} ${y - h}v${w * 2}"/>`;
  }).join("");

const gulls = `<path stroke="#222844" stroke-width="3" fill="none"
  d="M663 105q12-6 21 5 6-14 21-14m-96-31q16-10 27 6 11-16 29-14m-80 22q10-6 17 3 7-11 20-9"/>`;

export const dawn = plate("#ef9570", `
  <circle cx="856" cy="123" r="95" fill="#ffdb8d"/>
  <path fill="#ffcd9d" d="M291 94h382l-68 5H393zm414 13h237l-42 6h-79l-9-3H698zm108 15h352l-31 6H840z"/>
  ${water("#477697", "#afc7c1")}
  <path fill="#fcb887" d="M760 170h191l-12 9H782l19 5h128l-27 4h-99l-22 8h131l42 6H776l22 4h127l-11 6h-94l-25 7h115l-20 9h-94l40 6h43l37 8H801l27 10h65l-11 6h-61l-11 9h74l-18 4h-35l6 9h46l-10 4h-61z"/>
  ${island}${gulls}
  <path fill="#263860" d="M0 400L296 179Q739 194 973 400z"/>
  <path fill="#b59588" d="M0 400L296 179Q687 211 839 400z"/>
  <path fill="#ffddae" d="M0 400L296 179 110 400zM339 189q235 38 298 211h-29Q567 244 339 189z"/>
  <path fill="#39446b" d="M0 288l104-39 36-8 43-21 29 1 49-28 15 1L0 367z"/>
  ${posts(1)}
  <path fill="#1c2a48" d="M925 400l72-38 57-9 24-19 122 22v44z"/>
`, 1200, 400);

export const mile = plate("#f8ce8e", `
  <path fill="#bd8977" d="M0 114l158 20 112-14 93 23 153-2 90-26 91 19 124-16 97 21 238-15 44-23v102H0z"/>
  ${water("#558391", "#f7e0b0")}
  <path fill="#816161" d="M0 351l1200-118v167H0z"/>
  <path fill="#d39872" d="M0 372l1200-128v58L0 400z"/>
  <g transform="translate(439 260) rotate(-6)">
    <g fill="none" stroke="#1b2c4a" stroke-width="7">
      <circle r="48"/><circle cx="149" r="48"/>
      <path d="M0 0l47-70 29 73H0zm76 3 50-75 23 72M47-70h79l-6-27h29M47-70l-3-15H21"/>
    </g>
    <path fill="#172641" d="M34-78h25l35 77H67L31-50z"/>
    <path fill="#cf3929" d="M29-90l49-64 25 53 24 6v10l-39-5-7-10-12 23z"/>
    <circle cx="88" cy="-165" r="15" fill="#192641"/>
    <path fill="#a73726" d="M72-163q4-37 33-4z"/>
  </g>
  <path fill="#213157" d="M914 65h21v258h-21zM883 326l39-15 45 4 25 11-69 7zM0 399l205-29 195 30z"/>
  <path fill="#f8ebcc" stroke="#213157" stroke-width="7" d="M795 38h254v110H795z"/>
  <text fill="#213157" font-family="sans-serif" font-size="61" letter-spacing="3" font-weight="700" x="922" y="115" text-anchor="middle">43</text>
  ${gulls}
`, 1200, 400);

export const flood = plate("#686c95", `
  <circle cx="801" cy="67" r="35" fill="#ffcf9c"/>
  <path fill="#a08297" d="M0 94h1200v81H0z"/>
  ${water("#233960", "#65779a")}
  ${island}
  <path fill="#ffc671" d="M102 95h12v25h-12zm74 22h8v8h-8z"/>
  ${posts(.38)}
  <path fill="#edb18e" d="M756 171h108l-40 5h-43l14 5h33l-20 6h-41l28 3h47l-22 4h-54l26 5h39l-25 5h-29l31 7h34l-41 4h-30z"/>
  <path stroke="#b89999" stroke-width="3" d="M749 235h104m-64 16h26m-67 3h35m21 19h53m-92 32h65m14 15h51"/>
  <path fill="#172643" d="M965 400l65-27 68-7 12-10 90-42v86zM0 288l124 22 167 90H0z"/>
`, 1200, 400);

export const kitchen = plate("#222340", `
  <path fill="#465580" d="M81 0h692v358H81z"/>
  <circle cx="614" cy="96" r="64" fill="#e1dcc9"/>
  <path fill="#192744" d="M81 189h692v169H81z"/>
  <path fill="#7082a1" d="M548 189h127l-42 5h-55l12 6h53l-17 5h-44l13 8h67l-32 6h-68l35 6h45l-8 7h-64l19 7h59l-43 4h-23z"/>
  <path fill="#161c33" d="M76 206l89-43 66-3 74 31 70 15zM77 122h697v14H77zM393 0h25v325h-25zm367 0h40v333h-40z"/>
  <path fill="#f3b053" d="M150 171h9v12h-9zm32 0h9v12h-9zm34 8h8v10h-8z"/>
  <path fill="#c66b43" d="M0 331l1200-75v144H0z"/>
  <path fill="#f9b565" d="M944 137l-367 194 623 29-144-223z"/>
  <path fill="#241f32" d="M990 0h12v75h-12zM847 132l84-78h126l88 78z"/>
  <path fill="#fff3c0" d="M847 132h298l-40 15H888z"/>
  <g fill="#402235">
    <ellipse cx="751" cy="345" rx="131" ry="15"/>
    <path d="M734 255h87v70q-38 29-87 5zM390 277h80v67q-47 22-80 2z"/>
    <path d="M817 267q62-10 9 44m-438-23q-62-10-9 44" fill="none" stroke="#402235" stroke-width="14"/>
  </g>
  <path stroke="#f7c581" stroke-width="4" fill="none" d="M767 242q-20-19 0-44t0-41M425 255q-28-30 3-55"/>
  <path fill="#342638" stroke="#dc8152" stroke-width="5" d="M1092 160l108-10v216l-76 9z"/>
`, 1200, 400);
