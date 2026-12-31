// The macOS app icon on Apple's 1024 grid: an 824 body with a continuous corner. Small sizes get fewer, thicker marks.
function squircle(c,x,y,s,r){ // figma-like smooth corner
  const k=r*1.528665,a=[1.08849296,.86840694,.63149379,.37282383,.16905956,.07491139],R=r;
  const p=(t)=>t*R; const e=x+s,f=y+s;
  c.beginPath();c.moveTo(x+p(1.52866498),y);c.lineTo(e-p(1.52866498),y);
  const corner=(tx)=>{const P=(u,v)=>tx(p(u),p(v));
    c.bezierCurveTo(...P(1.08849296,0),...P(.86840694,0),...P(.63149379,.07491139));
    c.bezierCurveTo(...P(.37282383,.16905956),...P(.16905956,.37282383),...P(.07491139,.63149379));
    c.bezierCurveTo(...P(0,.86840694),...P(0,1.08849296),...P(0,1.52866498));};
  corner((u,v)=>[e-u,y+v]);c.lineTo(e,f-p(1.52866498));
  corner2((u,v)=>[e-v,f-u]);c.lineTo(x+p(1.52866498),f);
  corner((u,v)=>[x+u,f-v]);c.lineTo(x,y+p(1.52866498));
  corner2((u,v)=>[x+v,y+u]);c.closePath();
  function corner2(tx){const P=(u,v)=>tx(p(u),p(v));
    c.bezierCurveTo(...P(1.08849296,0),...P(.86840694,0),...P(.63149379,.07491139));
    c.bezierCurveTo(...P(.37282383,.16905956),...P(.16905956,.37282383),...P(.07491139,.63149379));
    c.bezierCurveTo(...P(0,.86840694),...P(0,1.08849296),...P(0,1.52866498));}
}
const mix=(a,b,t)=>a.map((v,i)=>v+(b[i]-v)*t), ramp=(s,t)=>{const n=(s.length-1)*Math.min(.9999,Math.max(0,t)),i=Math.floor(n);return mix(s[i],s[i+1],n-i)}, css=(c,a=1)=>`rgba(${c.map(Math.round)},${a})`;
const COLORS=[[92,214,255],[132,186,255],[196,160,255],[255,146,214],[255,164,104]];
const DIAL={n:20,lit:15,inn:186,out:326,w:44,bg:['#2f86ff','#3040ea','#4419b0'],ramp:COLORS};
function draw(c,px){const v={...DIAL};if(px<=64){v.n=px<=32?12:16;v.lit=Math.round(v.n*.71);v.w=px<=32?74:58;v.inn=px<=32?176:182;v.out=px<=32?338:332}
 c.save();c.scale(px/1024,px/1024);
 const X=100,S=824,r=S*.2237;
 if(px>32){c.save();c.shadowColor='rgba(0,0,0,.3)';c.shadowBlur=22*px/1024;c.shadowOffsetY=11*px/1024;squircle(c,X,X,S,r);c.fillStyle='#223';c.fill();c.restore()}
 c.save();squircle(c,X,X,S,r);c.clip();
 let g=c.createLinearGradient(260,X,760,X+S);v.bg.forEach((q,i)=>g.addColorStop(i/(v.bg.length-1),q));c.fillStyle=g;c.fillRect(0,0,1024,1024);
 g=c.createRadialGradient(330,150,0,330,150,640);g.addColorStop(0,'rgba(150,215,255,.55)');g.addColorStop(1,'rgba(150,215,255,0)');c.fillStyle=g;c.fillRect(0,0,1024,1024);
 g=c.createRadialGradient(512,512,120,512,512,400);g.addColorStop(0,'rgba(10,8,90,.16)');g.addColorStop(1,'rgba(10,8,90,0)');c.fillStyle=g;c.fillRect(0,0,1024,1024);
 const line=(i)=>{const a=-Math.PI/2+i*2*Math.PI/v.n;c.beginPath();c.moveTo(512+Math.cos(a)*(v.inn+v.w/2),512+Math.sin(a)*(v.inn+v.w/2));c.lineTo(512+Math.cos(a)*(v.out-v.w/2),512+Math.sin(a)*(v.out-v.w/2))};
 c.lineCap='round';
 for(let i=0;i<v.n;i++){const on=i<v.lit,col=ramp(v.ramp,i/(v.lit-1));line(i);
  if(!on){c.lineWidth=v.w*(px<=64?.9:.86);c.strokeStyle='rgba(215,225,255,.25)';c.stroke();continue}
  if(px>64){c.save();c.shadowColor=css(col,.75);c.shadowBlur=34*px/1024;c.lineWidth=v.w;c.strokeStyle=css(col);c.stroke();c.restore();
   c.save();c.filter=`blur(${8*px/1024}px)`;c.lineWidth=v.w*.34;c.strokeStyle='rgba(255,255,255,.72)';c.stroke();c.restore()}
  else{c.lineWidth=v.w;c.strokeStyle=css(col);c.stroke()}}
 // glass rim
 if(px>=64){g=c.createLinearGradient(300,X,720,X+S);g.addColorStop(0,'rgba(255,255,255,.75)');g.addColorStop(.35,'rgba(255,255,255,.12)');g.addColorStop(.7,'rgba(255,255,255,.08)');g.addColorStop(1,'rgba(255,255,255,.42)');squircle(c,X,X,S,r);c.lineWidth=12;c.strokeStyle=g;c.stroke()}
 c.restore();c.restore()}

if(typeof module!=='undefined')(async()=>{
 const {chromium}=require('playwright'),fs=require('fs'),os=require('os'),path=require('path');
 const b=await chromium.launch(),p=await b.newPage(),to=process.argv[2]||fs.mkdtempSync(path.join(os.tmpdir(),'icon-'));
 await p.addScriptTag({path:__filename});
 for(const n of [32,64,128,256,512]){const d=await p.evaluate(n=>{const o=document.createElement('canvas');o.width=o.height=n;draw(o.getContext('2d'),n);return o.toDataURL()},n);fs.writeFileSync(path.join(to,n+'.png'),Buffer.from(d.split(',')[1],'base64'))}
 await b.close();console.log(to)})()
