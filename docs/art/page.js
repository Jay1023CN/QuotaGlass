const fs=require('fs');const{chromium}=require('playwright');const{css,card,glow,marks}=require('./hero');
// Pictures of the two READMEs. The card and the dials are the app's own drawing (gallery-large in the Windows workflow).
const out='../readme/',edge='<div style="position:absolute;inset:0;border-radius:inherit;box-shadow:inset 0 0 0 2px #ffffff17;z-index:3"></div>';
const line=(t,x)=>`<div style="position:absolute;white-space:nowrap;${x}">${t}</div>`;
const words={
 '':{say:'剩余额度、今日可用、重置时间，常驻桌面',gap:'.025em',sections:['下载安装','首次接入','日常使用','节日表盘','来源与隐私'],win:['下载 Windows 版','Windows 10 / 11'],mac:['下载 macOS 版','Apple 芯片'],days:['春节','除夕','元宵','端午','中秋','国庆','冬至','元旦','儿童节','母亲节','父亲节','感恩节']},
 '.en':{say:'What’s left, today’s share, next reset',gap:'-.005em',sections:['Install','Connect','Everyday use','Festival dials','Sources & privacy'],win:['For Windows','Windows 10 / 11'],mac:['For macOS','Apple silicon'],days:['Spring Festival','Lunar Eve','Lantern','Dragon Boat','Mid-Autumn','National Day','Solstice','New Year','Children’s Day','Mother’s Day','Father’s Day','Thanksgiving']}};
const A={},N=5;
for(const[l,w]of Object.entries(words)){
A['hero'+l]=[1200,848,`${glow([[170,560,640,'#1f63d68c'],[640,650,420,'#4a57d850'],[1070,500,640,'#6a38e09c']])}
${line('QuotaGlass','left:70px;top:64px;font-size:128px;line-height:128px;font-weight:750;letter-spacing:-.04em')}
${line('macOS / Windows','right:78px;top:127px;font-size:40px;line-height:48px;font-weight:560;color:#aebce8;letter-spacing:-.005em')}
${line(w.say,`left:76px;top:213px;font-size:43px;line-height:60px;font-weight:600;letter-spacing:${w.gap}`)}
${line('<span style="color:#82c8ff">Codex</span><b></b><span style="color:#ffb891">Claude Code</span><b></b><span style="color:#cbadff">Antigravity</span>','left:77px;top:286px;font-size:40px;line-height:54px;font-weight:650;letter-spacing:-.008em')}${card(76,384,1048)}`,48];
w.sections.forEach((t,i)=>{const n=i+1;A[`section-${n}${l}`]=[1200,136,`${glow([[70,68,420,'#2465d880'],[1120,90,520,'#6a38e070']])}<svg style="position:absolute;left:40px;top:18px" width="100" height="100" viewBox="-54 -54 108 108">${marks(50,10,60,Math.round(60*n/N),'#6cc0ff','#ffffff3a',2.9)}</svg>
${line(n,'left:40px;top:18px;width:100px;line-height:100px;text-align:center;font-size:44px;font-weight:750')}${line(t,`left:174px;top:32px;font-size:50px;line-height:72px;font-weight:680;letter-spacing:${l?'-.01em':'.04em'}`)}`,40]});
const dl=([os,sub])=>[532,152,`<svg style="position:absolute;left:40px;top:44px" width="64" height="64" viewBox="0 0 64 64" fill="none" stroke="#fff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"><path d="M32 8v32M18 28l14 14 14-14M10 54h44"/></svg>${line(os,'left:136px;top:24px;font-size:43px;line-height:56px;font-weight:700;letter-spacing:.005em')}${line(sub,'left:137px;top:82px;font-size:36px;line-height:46px;font-weight:520;color:#e3e9ff')}`,46,'linear-gradient(160deg,#3f86ff,#5a4df0)'];
A['festivals'+l]=[1200,1098,`${glow([[190,300,680,'#1f63d68c'],[1060,760,680,'#6a38e09c']])}${w.days.map((n,i)=>{const x=44+i%4*282,y=44+Math.floor(i/4)*348;return`<img src="renders/${i}.webp" style="position:absolute;left:${x}px;top:${y}px;width:266px;height:266px;border-radius:48px;box-shadow:0 10px 26px #02061e66">${line(n,`left:${x}px;top:${y+270}px;width:266px;text-align:center;font-size:${l?36:40}px;line-height:56px;font-weight:620;letter-spacing:${l?'-.015em':'.04em'};text-indent:${l?0:'.04em'}`)}`}).join('')}`,48];
A['download-windows'+l]=dl(w.win);A['download-macos'+l]=dl(w.mac);
}
const el=k=>{const[w,h,x,r,bg]=A[k];return`<div class="h" id="${k}" style="width:${w}px;height:${h}px;border-radius:${r}px;background:${bg||'#0d1533'}">${x}${edge}</div>`};
(async()=>{fs.writeFileSync('page.html',`<style>${css}.h{font-feature-settings:'kern';color:#fff}b{display:inline-block;width:8px;height:8px;border-radius:8px;background:#6f81bd;margin:0 24px;vertical-align:9px}body{padding:0;background:transparent}</style>${Object.keys(A).map(el).join('')}`);
const b=await chromium.launch(),p=await b.newPage({viewport:{width:1200,height:900},deviceScaleFactor:1.5});await p.goto('file://'+__dirname+'/page.html');await p.evaluate(()=>document.fonts.ready);await p.waitForTimeout(400);
for(const k in A)await p.locator(`[id="${k}"]`).screenshot({path:out+k+'.png',omitBackground:true});await b.close()})()
