import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
const agy=process.argv.includes('--antigravity');
const target=agy?path.join(os.homedir(),'.gemini','antigravity-cli','settings.json'):path.join(process.env.CLAUDE_CONFIG_DIR||path.join(os.homedir(),'.claude'),'settings.json');
const command=`"${process.execPath}" "${fileURLToPath(new URL('./claude-status.mjs',import.meta.url)).replace(/\\/g,'/')}"${agy?' --antigravity':''}`;
let original;try{original=fs.readFileSync(target,'utf8')}catch(e){if(e.code!=='ENOENT')throw e; original='{}\n';}
const data=JSON.parse(original.replace(/^\uFEFF/,''));
if(data.statusLine?.command===command){console.log('Already connected');process.exit(0);}
if(data.statusLine!=null){console.error('Existing status line preserved. Connect manually or compose the existing command.');process.exit(2);}
if(data.disableAllHooks===true){console.error('Hooks disabled; configuration preserved.');process.exit(2);}
fs.mkdirSync(path.dirname(target),{recursive:true});
const backup=target+`.quotaglass-backup.${Date.now()}`;fs.writeFileSync(backup,original,{flag:'wx',mode:0o600});
const tmp=target+`.quotaglass.${process.pid}.tmp`;
data.statusLine={type:'command',command,...(agy?{enabled:true}:{})};fs.writeFileSync(tmp,JSON.stringify(data,null,2)+'\n',{flag:'wx',mode:0o600});
if(fs.existsSync(target)&&fs.readFileSync(target,'utf8')!==original){fs.unlinkSync(tmp);throw Error('Settings changed concurrently; no changes applied');}
fs.renameSync(tmp,target);console.log('Connected; quota is updated from normal local status-line input, without background model requests.');
