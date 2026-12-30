// A drawing is a list of layers [hex, width, path]; width 0 fills. Path: M L C Z and O cx cy rx ry.
const r=n=>+n.toFixed(2);
const P=(c,d)=>[c,0,d], S=(c,w,d)=>[c,w,d], O=(c,x,y,a,b=a)=>[c,0,`O ${r(x)} ${r(y)} ${r(a)} ${r(b)}`];
const poly=(c,p)=>[c,0,p.map((q,i)=>(i?'L':'M')+` ${r(q[0])} ${r(q[1])}`).join(' ')+' Z'];
const box=(c,x,y,w,h)=>poly(c,[[x,y],[x+w,y],[x+w,y+h],[x,y+h]]);
const star=(c,x,y,n,a,b,t=0)=>poly(c,Array.from({length:2*n},(_,i)=>{const g=t+i*Math.PI/n,q=i%2?b:a;return[x+q*Math.sin(g),y-q*Math.cos(g)]}));
// Apply a map to all points of layers (scale s, rotate t, move x,y)
const mv=(ls,x=0,y=0,s=1,t=0,sx=1)=>ls.map(([c,w,d])=>{const k=d.split(' ');let o=[],i=0;const m=(a,b)=>{a*=s*sx;b*=s;return[r(x+a*Math.cos(t)-b*Math.sin(t)),r(y+a*Math.sin(t)+b*Math.cos(t))]};
 while(i<k.length){const q=k[i++];o.push(q);if(q=='O'){const e=m(+k[i],+k[i+1]);if(t&&k[i+2]!=k[i+3]){o.pop();const X=+k[i],Y=+k[i+1],A=+k[i+2],B=+k[i+3],h=.5523;const f=(a,b)=>m(X+a*A,Y+b*B).join(' ');o.push('M',f(1,0),'C',f(1,h),f(h,1),f(0,1),'C',f(-h,1),f(-1,h),f(-1,0),'C',f(-1,-h),f(-h,-1),f(0,-1),'C',f(h,-1),f(1,-h),f(1,0),'Z')}else o.push(...e,r(+k[i+2]*s),r(+k[i+3]*s));i+=4}
 else if(q!='Z'){while(i<k.length&&!isNaN(k[i])){o.push(...m(+k[i],+k[i+1]));i+=2}}}return[c,r(w*s),o.join(' ')]});
const svg=ls=>ls.map(([c,w,d])=>{let out='',rest=d.replace(/O (\S+) (\S+) (\S+) (\S+)/g,(_,x,y,a,b)=>{out+=`<ellipse cx="${x}" cy="${y}" rx="${a}" ry="${b}" fill="${c}"/>`;return''}).trim();
 if(rest)out+=w?`<path d="${rest}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`:`<path d="${rest}" fill="${c}"/>`;return out}).join('');
const R=52; // set below from OUTER
function dial(ls,charms,col='#5bb8ff',shape){let o='';for(let i=0;i<72;i++){const a=i*Math.PI/36,on=i<27;o+=`<line x1="${(R-7.5)*Math.sin(a)}" y1="${-(R-7.5)*Math.cos(a)}" x2="${(R-1)*Math.sin(a)}" y2="${-(R-1)*Math.cos(a)}" stroke="${on?col:'#fff'}" stroke-opacity="${on?1:.38}" stroke-width="1.9" stroke-linecap="round"/>`}
 o+=`<text y="12" text-anchor="middle" fill="#fff" font-family="sans-serif" font-weight="600" font-size="22">38</text>`;
 if(charms)for(let i=1;i<8;i++){const a=i*Math.PI/4,q=R+5.5;o+=svg(mv(charms[i%charms.length],q*Math.sin(a),-q*Math.cos(a)))}
 return o+`<g transform="translate(0,${-R})">${svg(ls)}</g>`}
module.exports={P,S,O,poly,box,star,mv,svg,dial,R};
