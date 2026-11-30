import CoreGraphics
import Foundation
let owner = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "scormcraft-studio"
let list = (CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as NSArray?) as? [NSDictionary] ?? []
for w in list where (w["kCGWindowOwnerName"] as? String) == owner && (w["kCGWindowLayer"] as? Int) == 0 {
  let b = w["kCGWindowBounds"] as? NSDictionary ?? [:]
  print(w["kCGWindowNumber"]!, w["kCGWindowName"] ?? "", b["Width"] ?? 0, b["Height"] ?? 0)
}
