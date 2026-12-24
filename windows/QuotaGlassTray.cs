using System;
using System.IO;
using System.Drawing;
using System.Diagnostics;
using System.Collections;
using System.Collections.Generic;
using System.Web.Script.Serialization;
using System.Windows.Forms;

sealed class QuotaTray : ApplicationContext {
    readonly NotifyIcon icon;
    readonly ContextMenuStrip menu;
    readonly ToolStripMenuItem[] rows = new ToolStripMenuItem[3];
    readonly ToolStripMenuItem refreshItem;
    readonly Timer refreshClock = new Timer { Interval = 300000 };
    readonly Timer poll = new Timer { Interval = 750 };
    readonly string root, state;
    Process child;
    static readonly string[] ids = { "codex", "claude", "antigravity" };
    static readonly string[] names = { "Codex", "Claude", "Antigravity" };
    [STAThread] static void Main(string[] args) {
        if (args.Length != 1 || !File.Exists(Path.Combine(args[0], "src", "refresh.mjs"))) return;
        bool first; using (var mutex = new System.Threading.Mutex(true, "Local\\QuotaGlassTray", out first)) {
            if (!first) return;
            Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
            Application.Run(new QuotaTray(args[0]));
        }
    }
    QuotaTray(string project) {
        root = project;
        var data = Environment.GetEnvironmentVariable("QUOTAGLASS_DATA_DIR");
        state = Path.Combine(String.IsNullOrEmpty(data) ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "QuotaGlass") : data, "state.json");
        menu = new ContextMenuStrip();
        for(int i=0;i<3;i++) { rows[i]=new ToolStripMenuItem(names[i]+": waiting") { Enabled=false }; menu.Items.Add(rows[i]); }
        menu.Items.Add(new ToolStripSeparator());
        refreshItem = new ToolStripMenuItem("Refresh", null, (o,e) => Refresh()); menu.Items.Add(refreshItem);
        menu.Items.Add(new ToolStripMenuItem("Switch to desktop widget", null, (o,e)=>OpenWidget()));
        menu.Items.Add(new ToolStripMenuItem("Quit", null, (o,e)=>ExitThread()));
        icon = new NotifyIcon { Icon=SystemIcons.Information, Text="QuotaGlass", Visible=true, ContextMenuStrip=menu };
        refreshClock.Tick += (o,e)=>Refresh();
        poll.Tick += (o,e)=>{ if(child==null || !child.HasExited) return; var code=child.ExitCode; child.Dispose(); child=null; poll.Stop(); refreshItem.Enabled=true; if(code==0) LoadState(); };
        LoadState(); Refresh(); refreshClock.Start();
    }
    static object Get(object obj,string key) { var d=obj as IDictionary<string,object>; object v; return d!=null&&d.TryGetValue(key,out v)?v:null; }
    static string Text(object obj) { return obj==null?"":Convert.ToString(obj,System.Globalization.CultureInfo.InvariantCulture); }
    static string Percentage(object obj) { double x; return Double.TryParse(Text(obj),System.Globalization.NumberStyles.Any,System.Globalization.CultureInfo.InvariantCulture,out x)?Math.Round(x)+"%":"?"; }
    void LoadState() {
        try {
            var parsed=new JavaScriptSerializer().DeserializeObject(File.ReadAllText(state)); var providers=Get(parsed,"providers") as IEnumerable;
            var tips=new List<string>();
            for(int i=0;i<3;i++) {
                object p=null; if(providers!=null) foreach(var probe in providers) if(Text(Get(probe,"id"))==ids[i]) {p=probe;break;}
                var items=new List<string>(); var windows=Get(p,"windows") as IEnumerable;
                if(windows!=null) foreach(var w in windows) { long reset; if(!Int64.TryParse(Text(Get(w,"resetAt")),out reset)||reset<=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()) continue; items.Add(Text(Get(w,"label"))+" "+Percentage(Get(w,"remaining"))); }
                string value=items.Count>0?String.Join(" / ",items):"unavailable";
                if(items.Count>0&&Text(Get(p,"status"))!="live") value+=" (stale)";
                rows[i].Text=names[i]+": "+value; tips.Add(names[i]+" "+(items.Count>0?items[0]:"?"));
            }
            var tip=String.Join(" | ",tips); icon.Text=tip.Length>63?tip.Substring(0,63):tip;
        } catch { /* Keep previous known state; next refresh retries. */ }
    }
    void Refresh() {
        if(child!=null)return;
        try {
            var node=Environment.GetEnvironmentVariable("QUOTAGLASS_NODE"); if(String.IsNullOrEmpty(node))node="node.exe";
            var start=new ProcessStartInfo(node, "\""+Path.Combine(root,"src","refresh.mjs")+"\"") { UseShellExecute=false, CreateNoWindow=true, WorkingDirectory=root, WindowStyle=ProcessWindowStyle.Hidden };
            child=Process.Start(start); refreshItem.Enabled=false; poll.Start();
        } catch {refreshItem.Enabled=true;}
    }
    void OpenWidget() { try {Process.Start(new ProcessStartInfo(Path.Combine(root,"windows","Open-QuotaGlass.cmd")) { UseShellExecute=true, WorkingDirectory=root }); ExitThread();} catch {} }
    protected override void ExitThreadCore() {
        refreshClock.Stop(); poll.Stop(); refreshClock.Dispose(); poll.Dispose();
        if(child!=null) {try{if(!child.HasExited)child.Kill();}catch{}child.Dispose();}
        icon.Visible=false;icon.Dispose();menu.Dispose();base.ExitThreadCore();
    }
}
