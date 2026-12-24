import AppKit
import SwiftUI
import Foundation

struct Plan: Decodable { let state: String; let remaining: Double; let deadline: Double; let conditional: Bool?; let eta: Double?; let budgetToday: Double?; let safeRate:Double?; let confidence:String? }
struct Quota: Decodable, Identifiable {let id:String;let label:String;let remaining:Double;let resetAt:Double;let durationMinutes:Int?;let group:String?;let plan:Plan?}
struct BankPlan:Decodable {let count:Int;let expiresAt:Double?;let advice:String;let plannedAt:Double?}
struct Provider:Decodable,Identifiable {let id:String;let name:String;let status:String;let windows:[Quota];let message:String?;var bankPlan:BankPlan?=nil}
struct ResetSignal:Decodable {struct Schedule:Decodable{let at:Double;let url:String};struct Latest:Decodable{let type:String;let at:Double?;let url:String};let scheduled:Schedule?;let latest:Latest?;let watch:Bool;let checkedAt:Double}
struct Snapshot:Decodable{let updatedAt:Double;let mode:String;let providers:[Provider];let resetSignal:ResetSignal?}
let support=FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/QuotaGlass")
func compactTime(_ ms:Double)->String {let m=max(0,Int((ms/60000).rounded(.up)));if m<60{return "\(m)m"};let h=m/60;return h<24 ? "\(h)h \(m%60)m":"\(h/24)d \(h%24)h"}
func rounded(_ n:Double)->String {String(Int(n.rounded()))+"%"}

final class Model:ObservableObject {
    @Published var snapshot:Snapshot?; @Published var refreshing=false; @Published var error=false
    let demo:Bool; let source:URL; private var task:Process?; private var timer:Timer?
    init(demo:Bool){self.demo=demo;source=support.appendingPathComponent(demo ? "demo.json":"state.json");load()}
    func load(){if let d=try? Data(contentsOf:source),let s=try? JSONDecoder().decode(Snapshot.self,from:d){snapshot=s}}
    func start(){refresh();timer=Timer.scheduledTimer(withTimeInterval:300,repeats:true){[weak self] _ in self?.refresh()}}
    func stop(){timer?.invalidate();task?.terminate()}
    func refresh(){guard !refreshing else{return};let res=Bundle.main.resourceURL!;let fm=FileManager.default
        let bundled=res.appendingPathComponent("bin/node").path
        let home=fm.homeDirectoryForCurrentUser.path
        let nvm=(try? fm.contentsOfDirectory(atPath:home+"/.nvm/versions/node"))?.sorted().reversed().map{home+"/.nvm/versions/node/"+$0+"/bin/node"} ?? []
        let candidates=[bundled,ProcessInfo.processInfo.environment["QUOTAGLASS_NODE"] ?? "","/opt/homebrew/bin/node","/usr/local/bin/node"]+Array(nvm)
        guard let node=candidates.first(where:{!$0.isEmpty&&fm.isExecutableFile(atPath:$0)}) else {error=true;return}
        let p=Process();p.executableURL=URL(fileURLWithPath:node);p.arguments=[res.appendingPathComponent("src/refresh.mjs").path]+(demo ? ["--demo"]:[]);p.standardOutput=FileHandle.nullDevice;p.standardError=FileHandle.nullDevice
        var env=ProcessInfo.processInfo.environment;env["PATH"]="/opt/homebrew/bin:/usr/local/bin:\(home)/.local/bin:\(home)/.gemini/bin:"+(env["PATH"] ?? "/usr/bin:/bin");p.environment=env
        refreshing=true;error=false;task=p
        p.terminationHandler={[weak self] process in DispatchQueue.main.async{guard let self else{return};self.refreshing=false;self.error=process.terminationStatus != 0;if !self.error{self.load()};self.task=nil}}
        do{try p.run()}catch{refreshing=false;self.error=true;task=nil}
    }
}

struct Ring:View {
    let quotas:[Quota];let tint:Color
    @Environment(\.accessibilityReduceMotion) var reduceMotion
    var body:some View{ZStack{
        if let outer=quotas.first {
            Circle().strokeBorder(.white.opacity(0.15),lineWidth:5).frame(width:68,height:68)
            Circle().trim(from:0,to:max(0,min(1,outer.remaining/100))).stroke(color(outer),style:StrokeStyle(lineWidth:5,lineCap:.round)).rotationEffect(.degrees(-90)).frame(width:63,height:63)
            if quotas.count>1 {let inner=quotas[1];Circle().strokeBorder(.white.opacity(0.13),lineWidth:4).frame(width:52,height:52);Circle().trim(from:0,to:max(0,min(1,inner.remaining/100))).stroke(color(inner).opacity(0.85),style:StrokeStyle(lineWidth:4,lineCap:.round)).rotationEffect(.degrees(-90)).frame(width:48,height:48)}
            VStack(spacing:1){Text(rounded(outer.remaining)).font(.system(size:16,weight:.semibold,design:.rounded)).monospacedDigit();if quotas.count>1{Text("\(quotas[1].label) \(rounded(quotas[1].remaining))").font(.system(size:9,weight:.medium,design:.rounded)).monospacedDigit().foregroundStyle(.secondary)}else{Text(outer.label).font(.system(size:9,weight:.medium)).foregroundStyle(.secondary)}}
        }else{Circle().strokeBorder(.white.opacity(0.13),style:StrokeStyle(lineWidth:4,dash:[2,5])).frame(width:68,height:68);Text("—").font(.system(size:18,weight:.medium)).foregroundStyle(.secondary)}
    }.frame(width:70,height:70).animation(reduceMotion ? nil : .easeInOut(duration:0.38),value:quotas.map(\.remaining)).accessibilityElement(children:.combine)}
    func color(_ q:Quota)->Color{q.remaining<=10 ? Color(red:1,green:0.48,blue:0.44):q.remaining<=25 ? Color(red:1,green:0.76,blue:0.38):tint}
}

func calendarTime(_ ms:Double)->String {
 let d=Date(timeIntervalSince1970:ms/1000);let f=DateFormatter();f.locale=Locale(identifier:"zh_CN");f.timeZone = .current
 if Calendar.current.isDateInToday(d){f.dateFormat="HH:mm";return "今天 "+f.string(from:d)}
 if Calendar.current.isDateInTomorrow(d){f.dateFormat="HH:mm";return "明天 "+f.string(from:d)}
 f.dateFormat="M/d HH:mm";return f.string(from:d)
}
struct QuotaRow:View {
 let provider:Provider;let now:Double
 var ordered:[Quota]{let available=provider.windows.filter{$0.resetAt>now};let groups=Dictionary(grouping:available,by:{$0.group ?? "default"});let selected=groups.values.sorted{($0.map(\.remaining).min() ?? 101)<($1.map(\.remaining).min() ?? 101)}.first ?? [];return selected.sorted{($0.durationMinutes ?? 0)>($1.durationMinutes ?? 0)}.prefix(2).map{$0}}
 var color:Color{switch provider.id{case "codex":return Color(red:0.74,green:0.95,blue:0.87);case "claude":return Color(red:1,green:0.76,blue:0.58);default:return Color(red:0.75,green:0.84,blue:1)}}
 var next:Quota?{let hot=ordered.filter{$0.plan?.state=="depleting"||$0.plan?.state=="empty"};if !hot.isEmpty{return hot.min{($0.plan?.eta ?? 0)<($1.plan?.eta ?? 0)}};return ordered.min{$0.resetAt<$1.resetAt}}
 var timeline:String{if provider.status=="stale"{return "数据待刷新"};guard let w=next else{return "待连接"};if w.plan?.state=="empty"{return "等待恢复 · "+calendarTime(w.resetAt)};if let eta=w.plan?.eta,eta<w.resetAt{return "预计用尽 · "+calendarTime(eta)};return "下次重置 · "+calendarTime(w.resetAt)}
 var today:String{guard provider.status != "stale",let w=ordered.first,let b=w.plan?.budgetToday else{return "—"};return rounded(b)}
 var windowText:String{ordered.map{("\($0.label) \(rounded($0.remaining))")}.joined(separator:" · ")}
 var body:some View {
  HStack(spacing:13){Ring(quotas:ordered,tint:color).scaleEffect(0.92).frame(width:66,height:66)
   VStack(alignment:.leading,spacing:3){HStack(spacing:4){Text(provider.id=="claude" ? "Claude":provider.name).font(.system(size:15,weight:.semibold));if provider.status=="stale"{Circle().fill(.orange).frame(width:5,height:5)}};Text(windowText.isEmpty ? "未连接" : windowText).font(.system(size:11,weight:.medium,design:.rounded)).foregroundStyle(.white.opacity(0.78)).monospacedDigit().lineLimit(1);Text(timeline).font(.system(size:10.5)).foregroundStyle(.white.opacity(0.64)).lineLimit(1)}
   Spacer(minLength:5)
   VStack(alignment:.trailing,spacing:2){Text(today).font(.system(size:23,weight:.medium,design:.rounded)).monospacedDigit().foregroundStyle(.white);Text(ordered.first?.plan?.conditional==true ? "今日计划*":"今日建议").font(.system(size:10)).foregroundStyle(.white.opacity(0.70))}
  }.frame(height:69).opacity(provider.status=="stale" ? 0.65:1).help((provider.message ?? "")+"\n"+ordered.map{"\($0.label) · 重置 \(calendarTime($0.resetAt))"}.joined(separator:"\n"))
 }
}
struct WidgetView:View {
 @ObservedObject var model:Model
 var now:Double{Date().timeIntervalSince1970*1000}
 var providers:[Provider]{model.snapshot?.providers ?? [Provider(id:"codex",name:"Codex",status:"unavailable",windows:[],message:nil),Provider(id:"claude",name:"Claude Code",status:"unavailable",windows:[],message:nil),Provider(id:"antigravity",name:"Antigravity",status:"unavailable",windows:[],message:nil)]}
 var bank:BankPlan?{model.snapshot?.providers.first(where:{$0.id=="codex"})?.bankPlan}
 var planTitle:String{if model.snapshot?.resetSignal?.scheduled != nil{return "Codex · 重置预告"};if let b=bank{return "Codex · 重置券 \(b.count) 张"};return "计划 · 保留到重置"}
 var planText:String{if let s=model.snapshot?.resetSignal?.scheduled{return "预计 \(calendarTime(s.at)) 重置，等待账户确认"};if let b=bank {if let deadline=b.expiresAt{if let p=b.plannedAt{return "\(calendarTime(deadline)) 到期 · \(calendarTime(p)) 前核查兑换"};return "\(calendarTime(deadline)) 到期 · 暂缓兑换"};return "到期时间未知 · 手动查看账户"};return "按各平台剩余时间分配今日额度"}
 var body:some View{
  VStack(alignment:.leading,spacing:7){HStack{Text("额度计划").font(.system(size:15,weight:.semibold));if model.demo{Text("演示").font(.system(size:10)).foregroundStyle(.secondary)};Spacer();if model.error{Text("更新失败").font(.system(size:10)).foregroundStyle(.orange)};Button(action:{model.refresh()}){Image(systemName:"arrow.clockwise").font(.system(size:13,weight:.medium)).rotationEffect(.degrees(model.refreshing ? 90:0))}.buttonStyle(.plain).disabled(model.refreshing).help("刷新额度").opacity(model.refreshing ? 0.55:0.82)}
   VStack(spacing:2){ForEach(providers){p in QuotaRow(provider:p,now:now);if p.id != "antigravity"{Rectangle().fill(.white.opacity(0.13)).frame(height:0.5).padding(.leading,79)}}}
   Rectangle().fill(.white.opacity(0.17)).frame(height:0.5)
   HStack(alignment:.center,spacing:9){Image(systemName:bank != nil ? "ticket.fill":"clock.arrow.circlepath").font(.system(size:19,weight:.medium)).foregroundStyle(bank != nil ? Color(red:1,green:0.82,blue:0.58):.white.opacity(0.75));VStack(alignment:.leading,spacing:4){Text(planTitle).font(.system(size:12,weight:.semibold));Text(planText).font(.system(size:10.5)).foregroundStyle(.white.opacity(0.77)).lineLimit(2).fixedSize(horizontal:false,vertical:true)};Spacer(minLength:0)}.help("* 为条件规划；不代表额度已重置，不会自动兑换。")
  }.padding(17).frame(width:350,height:322).foregroundStyle(.white).preferredColorScheme(.dark)
 }
}
final class AppDelegate:NSObject,NSApplicationDelegate,NSWindowDelegate{
 let model=Model(demo:CommandLine.arguments.contains("--demo"));var panel:NSPanel!;var item:NSStatusItem!;var floating=false
 func applicationDidFinishLaunching(_ n:Notification){let f=NSRect(x:0,y:0,width:350,height:322);panel=NSPanel(contentRect:f,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false);panel.title="QuotaGlass";panel.isOpaque=false;panel.backgroundColor = .clear;panel.hasShadow=true;panel.isMovableByWindowBackground=true;panel.hidesOnDeactivate=false;panel.collectionBehavior=[.canJoinAllSpaces,.stationary,.ignoresCycle];panel.delegate=self
  let host=NSHostingView(rootView:WidgetView(model:model));host.frame=f;host.autoresizingMask=[.width,.height]
  if #available(macOS 26.0, *) {let glass=NSGlassEffectView(frame:f);glass.style = .regular;glass.cornerRadius=27;glass.tintColor=NSColor.black.withAlphaComponent(0.23);glass.contentView=host;panel.contentView=glass}
  else {let glass=NSVisualEffectView(frame:f);glass.blendingMode = .behindWindow;glass.material = .hudWindow;glass.state = .active;glass.wantsLayer=true;glass.layer?.cornerRadius=27;glass.layer?.cornerCurve = .continuous;glass.layer?.masksToBounds=true;glass.addSubview(host);panel.contentView=glass}
  if let screen=NSScreen.main{let v=screen.visibleFrame;let x=UserDefaults.standard.object(forKey:"x") as? Double ?? v.minX+18;let y=UserDefaults.standard.object(forKey:"y") as? Double ?? v.maxY-540;panel.setFrameOrigin(NSPoint(x:max(v.minX,min(v.maxX-350,x)),y:max(v.minY,min(v.maxY-322,y))))}
  desktopMode();panel.orderFrontRegardless();item=NSStatusBar.system.statusItem(withLength:NSStatusItem.squareLength);item.button?.image=NSImage(systemSymbolName:"gauge.with.dots.needle.50percent",accessibilityDescription:"QuotaGlass");let menu=NSMenu();menu.addItem(withTitle:"刷新额度",action:#selector(refresh),keyEquivalent:"r");menu.addItem(withTitle:"显示 / 隐藏",action:#selector(toggle),keyEquivalent:"h");menu.addItem(withTitle:"切换桌面 / 浮窗",action:#selector(mode),keyEquivalent:"f");menu.addItem(withTitle:"重置公告（Codex Resets）",action:#selector(news),keyEquivalent:"");menu.addItem(.separator());menu.addItem(withTitle:"退出 QuotaGlass",action:#selector(quit),keyEquivalent:"q");menu.items.forEach{$0.target=self};item.menu=menu;model.start()
 }
 func desktopMode(){panel.level=NSWindow.Level(rawValue:Int(CGWindowLevelForKey(.desktopIconWindow))+1)}
 @objc func refresh(){model.refresh()};@objc func toggle(){if panel.isVisible{panel.orderOut(nil)}else{panel.orderFrontRegardless()}};@objc func mode(){floating.toggle();if floating{panel.level = .floating}else{desktopMode()};panel.orderFrontRegardless()};@objc func news(){NSWorkspace.shared.open(URL(string:"https://codex-resets.com/")!)};@objc func quit(){model.stop();NSApp.terminate(nil)}
 func windowDidMove(_ n:Notification){UserDefaults.standard.set(panel.frame.minX,forKey:"x");UserDefaults.standard.set(panel.frame.minY,forKey:"y")}
}
let app=NSApplication.shared;app.setActivationPolicy(.accessory)
if let idx=CommandLine.arguments.firstIndex(of:"--render"),CommandLine.arguments.count>idx+1{
 let model=Model(demo:CommandLine.arguments.contains("--demo"));let host=NSHostingView(rootView:WidgetView(model:model).background(Color(red:0.17,green:0.20,blue:0.27),in:RoundedRectangle(cornerRadius:24,style:.continuous)));host.frame=NSRect(x:0,y:0,width:350,height:322);host.layoutSubtreeIfNeeded()
 if let rep=host.bitmapImageRepForCachingDisplay(in:host.bounds){host.cacheDisplay(in:host.bounds,to:rep);if let png=rep.representation(using:.png,properties:[:]){try? png.write(to:URL(fileURLWithPath:CommandLine.arguments[idx+1]))}}
 exit(0)
}
let delegate=AppDelegate();app.delegate=delegate;app.run()
