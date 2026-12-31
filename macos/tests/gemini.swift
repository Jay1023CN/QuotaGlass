import Foundation

@main struct GeminiHarness {
 static func main() throws {
    let now=ISO8601DateFormatter().date(from:"2026-12-31T10:19:00Z")!.timeIntervalSince1970*1000
    func reading(_ id:String, connected:Bool=true, stale:Bool=false)->Reading {
        let rows: [[String:Any]] = connected ? [[
            "id":id == "gemini" ? "gemini:5h" : id+":300", "label":"5h", "remaining":95,
            "resetAt":now+99*60000, "observedAt":stale ? now-20*60000 : now, "durationMinutes":300,
        ]] : []
        let provider: [String:Any] = ["id":id,"name":id=="gemini" ? "Gemini" : id,
                                      "status":connected ? "live" : "unavailable","windows":rows]
        let p=try! JSONDecoder().decode(Provider.self,from:JSONSerialization.data(withJSONObject:provider))
        return Reading(p,event:nil,now:now)
    }
    // Antigravity needs its official Gemini Models group; use standalone demo fixture for layout.
    func sample(_ id:String, connected:Bool=true)->Reading {
        if id != "antigravity" { return reading(id,connected:connected) }
        let p: [String:Any] = ["id":id,"name":id,"status":"live",
                                "windows":connected ? [["id":"antigravity:Gemini Models:5h","group":"Gemini Models","label":"5h",
                                                         "remaining":95,"resetAt":now+99*60000,"observedAt":now,"durationMinutes":300]] : []]
        return Reading(try! JSONDecoder().decode(Provider.self,from:JSONSerialization.data(withJSONObject:p)),event:nil,now:now)
    }
    let all = providerIDs.map { sample($0) }
    precondition(all.allSatisfy(\.isConnected))
    for hidden in providerIDs {
        let visible=visibleProviderIDs(all,showsAll:false,hidden:hidden)
        precondition(visible.count == 3 && !visible.contains(hidden))
        let popup = visibleProviderIDs(all, showsAll:false, hidden:hidden, including:hidden)
        precondition(popup.count == 3 && popup.contains(hidden))
    }
    precondition(visibleProviderIDs(all,showsAll:false,hidden:"invalid")==["codex","antigravity","gemini"])
    for absent in providerIDs {
        let readings=providerIDs.map{sample($0,connected:$0 != absent)}
        for showsAll in [false,true] {
            let visible=visibleProviderIDs(readings,showsAll:showsAll,hidden:"claude")
            precondition(visible.count==3 && !visible.contains(absent))
        }
    }
    precondition(reading("gemini",stale:true).isStale)
    let row: [String:Any] = ["id":"gemini:5h","label":"5h","remaining":95,"resetAt":now-1,"observedAt":now-1000,"durationMinutes":300]
    let expired: [String:Any] = ["id":"gemini","name":"Gemini","status":"live","windows":[row]]
    let p=try JSONDecoder().decode(Provider.self,from:JSONSerialization.data(withJSONObject:expired))
    precondition(!Reading(p,event:nil,now:now).isConnected)
    print("Gemini layout, stale status and expiry: 18 checks passed")
 }
}
