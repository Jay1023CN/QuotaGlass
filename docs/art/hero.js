const fs=require('fs');const{chromium}=require('playwright');const F=__dirname+'/node_modules/';
const marks=(R,len,n,on,col,off,w)=>Array.from({length:n},(_,i)=>{const a=i*2*Math.PI/n;return`<line x1="${(R-len)*Math.sin(a)}" y1="${-(R-len)*Math.cos(a)}" x2="${R*Math.sin(a)}" y2="${-R*Math.cos(a)}" stroke="${i<on?col:off}" stroke-width="${w}" stroke-linecap="round"/>`}).join('');
const css=`@import url('file://${F}@fontsource-variable/noto-sans-sc/index.css');@import url('file://${F}@fontsource-variable/manrope/index.css');
*{margin:0;box-sizing:border-box}body{font-family:'Manrope Variable','Noto Sans SC Variable';color:#fff;-webkit-font-smoothing:antialiased;font-feature-settings:'kern','palt'}
.h{position:relative;width:1200px;overflow:hidden;border-radius:36px;background:#0c1330}
.bg{position:absolute;inset:0}.card{position:absolute;overflow:hidden}.card img{position:absolute}
.t{font-weight:750;letter-spacing:-.045em;line-height:1}.s{font-weight:520;color:#d5def7;line-height:1.5;letter-spacing:.01em}.k{font-weight:600;letter-spacing:.015em;color:#a9b8e6}`;
const card=(x,y,w,extra='')=>{const s=w/1044,h=357*s;return`<div class="card" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px;border-radius:${61*s}px;${extra}"><img src="file://${__dirname}/card.webp" style="width:${1160*s}px;left:${-58.5*s}px;top:${-57.5*s}px"></div><div style="position:absolute;left:${x}px;top:${y}px;width:${w}px;height:${h}px;border-radius:${61*s}px;box-shadow:0 ${30*s}px ${80*s}px rgba(2,6,30,.55),0 ${6*s}px ${18*s}px rgba(2,6,30,.35);z-index:0"></div>`.replace('class="card" style="','class="card" style="z-index:1;')};
const glow=(l)=>`<div class="bg" style="background:${l.map(([x,y,r,c])=>`radial-gradient(${r}px ${r*.8}px at ${x}px ${y}px,${c},transparent)`).join(',')}"></div>`;
const P3=`<span style="color:#7cc4ff">Codex</span><i></i><span style="color:#ffb48a">Claude Code</span><i></i><span style="color:#c9a8ff">Antigravity</span>`;
const dots='<style>i{display:inline-block;width:5px;height:5px;border-radius:5px;background:#5d6ea8;margin:0 18px;vertical-align:middle}</style>';
const V={
A:`<div class="h" style="height:500px">${glow([[620,140,420,'#2b6fe066'],[880,200,420,'#e2603a55'],[1130,260,420,'#7a3cf088']])}
 <div class="t" style="position:absolute;left:60px;top:86px;font-size:80px">Quota<br>Glass</div><div class="s" style="position:absolute;left:62px;top:276px;font-size:29px">AI 编程额度<br>常驻桌面</div><div class="k" style="position:absolute;left:62px;top:392px;font-size:22px">macOS · Windows</div>${card(420,122,740)}</div>`,
B:`<div class="h" style="height:640px">${glow([[260,460,520,'#2b6fe077'],[600,480,460,'#e2603a55'],[960,460,520,'#7a3cf099']])}
 <div class="t" style="position:absolute;left:0;right:0;top:62px;text-align:center;font-size:92px">QuotaGlass</div><div class="s" style="position:absolute;left:0;right:0;top:174px;text-align:center;font-size:32px">AI 编程额度还剩多少，常驻桌面随时看</div>${card(110,262,980)}</div>`,
C:`${dots}<div class="h" style="height:700px">${glow([[200,420,560,'#2468d877'],[610,470,430,'#dc5a3555'],[1010,420,560,'#6f35e899']])}
 <div class="t" style="position:absolute;left:76px;top:66px;font-size:96px">QuotaGlass</div><div class="k" style="position:absolute;left:80px;top:184px;font-size:28px">${P3}</div>
 <div class="s" style="position:absolute;right:76px;top:78px;text-align:right;font-size:32px;line-height:1.56">额度剩多少、今天能用多少、<br>什么时候重置，一眼看完</div>${card(76,268,1048)}</div>`};
module.exports={css,V,card,glow,marks,F};
if(require.main===module)(async()=>{const b=await chromium.launch(),p=await b.newPage({viewport:{width:1220,height:1900}});fs.writeFileSync('hero.html',`<style>${css}body{background:#fff;padding:10px}.h{margin-bottom:14px}</style>${Object.values(V).join('')}`);await p.goto('file://'+__dirname+'/hero.html');await p.evaluate(()=>document.fonts.ready);await p.waitForTimeout(500);await p.screenshot({path:'h1.png'});await b.close()})();
