#![allow(clippy::unwrap_used)]

mod common;

use common::{file_formats, format_styled};
use xfmt_format::Style;

/// The expected texts are what swift-format writes when its rules are off.
#[track_caller]
fn formats(source: &str, expected: &str) {
    file_formats("a.swift", source, expected);
}

#[test]
fn declarations_are_spaced_and_indented() {
    formats(
        r##"@MainActor public final class Cache<Key:Hashable,Value>:Store , Sendable where Key:Sendable{
private var items:[Key:Value]=[:]
  var isEmpty:Bool{items.isEmpty}
    var total:Int{get{ count }set{count=newValue}}
@discardableResult func insert(_ value:Value,for key:Key,replacing isReplacing:Bool=true)async throws->Value?{return nil}
init?(){}
deinit{ close() }
subscript(key:Key)->Value?{items[key]}
static func==(first:Cache,second:Cache)->Bool{true}
}
enum Shape:Equatable{case circle(radius:Double),square(Double)
indirect case group([Shape])}
"##,
        r##"@MainActor public final class Cache<Key: Hashable, Value>: Store, Sendable where Key: Sendable {
  private var items: [Key: Value] = [:]
  var isEmpty: Bool { items.isEmpty }
  var total: Int {
    get { count }
    set { count = newValue }
  }
  @discardableResult func insert(_ value: Value, for key: Key, replacing isReplacing: Bool = true)
    async throws -> Value?
  { return nil }
  init?() {}
  deinit { close() }
  subscript(key: Key) -> Value? { items[key] }
  static func == (first: Cache, second: Cache) -> Bool { true }
}
enum Shape: Equatable {
  case circle(radius: Double), square(Double)
  indirect case group([Shape])
}
"##,
    );
}

#[test]
fn short_blocks_stay_on_one_line() {
    formats(
        r##"func f(_ x:Int?)throws{
guard let x,x>1 else{return}
if x==1{a()}else if case .some(let y)=z,y>2{b()}else{c()}
for case let item? in items where item.isReady{print(item)}
switch x{case 1,2:a()
case let y where y>3:
b()
default:break}
repeat{x+=1}while x<10
do{try g()}catch let error as E{throw error}catch{}
defer{done()}
outer:while true{break outer}
}
"##,
        r##"func f(_ x: Int?) throws {
  guard let x, x > 1 else { return }
  if x == 1 { a() } else if case .some(let y) = z, y > 2 { b() } else { c() }
  for case let item? in items where item.isReady { print(item) }
  switch x {
  case 1, 2: a()
  case let y where y > 3:
    b()
  default: break
  }
  repeat { x += 1 } while x < 10
  do { try g() } catch let error as E { throw error } catch {}
  defer { done() }
  outer: while true { break outer }
}
"##,
    );
}

#[test]
fn branches_closures_and_literals_are_expressions() {
    formats(
        r##"let label=if isOn{"on"}else{"off"}
let size=switch kind{case .small:1
default:2}
let names=people.filter{$0.age>18}.map(\.name).sorted{first,second in first<second}
let pattern = /a[b-z]+\/c/
let raw=#"a "quoted" \#(name)"#
let range=0..<10,other=1...3
let value=a ? b:c
let sum=a*b+c<<2
let closure:@Sendable(inout Int,String)async throws->Void={[weak self]number,_ in self?.run(number)}
let macro=#stringify(a+b)
"##,
        r##"let label = if isOn { "on" } else { "off" }
let size =
  switch kind {
  case .small: 1
  default: 2
  }
let names = people.filter { $0.age > 18 }.map(\.name).sorted { first, second in first < second }
let pattern = /a[b-z]+\/c/
let raw = #"a "quoted" \#(name)"#
let range = 0..<10, other = 1...3
let value = a ? b : c
let sum = a * b + c << 2
let closure: @Sendable (inout Int, String) async throws -> Void = { [weak self] number, _ in
  self?.run(number)
}
let macro = #stringify(a + b)
"##,
    );
}

#[test]
fn long_lines_break_at_the_outermost_place() {
    formats(
        r##"let endpoint = client.request("https://example.com/a/long/path", method: .post, parameters: parameters, encoder: encoder)
let result = session.request(url).validate(statusCode: 200..<300).responseDecodable(of: Reply.self).map(\.value).cache()
if firstConditionThatIsLong && secondConditionThatIsLong || thirdConditionThatIsLong, let value = compute(first, second) { go() }
func aFunctionWithManyParameters<Element: Sendable>(first: Element, second: [Element], third: Int) async throws -> [Element] where Element: Hashable {}
let total = firstNumberWithALongName + secondNumberWithALongName * thirdNumberWithALongName - fourthNumber
let names = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"]
"##,
        r##"let endpoint = client.request(
  "https://example.com/a/long/path", method: .post, parameters: parameters, encoder: encoder)
let result = session.request(url).validate(statusCode: 200..<300).responseDecodable(of: Reply.self)
  .map(\.value).cache()
if firstConditionThatIsLong && secondConditionThatIsLong || thirdConditionThatIsLong,
  let value = compute(first, second)
{
  go()
}
func aFunctionWithManyParameters<Element: Sendable>(first: Element, second: [Element], third: Int)
  async throws -> [Element] where Element: Hashable
{}
let total =
  firstNumberWithALongName + secondNumberWithALongName * thirdNumberWithALongName - fourthNumber
let names = [
  "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
]
"##,
    );
}

#[test]
fn packs_opaque_types_and_macros_are_read() {
    formats(
        r##"func pack<each T:View>(_ value:repeat each T)->(repeat each T)where repeat each T:Equatable{(repeat each value)}
func make()->some View&Sendable{EmptyView()}
let erased:any Collection<Int>=[1]
struct Vector<let count:Int>{var items:[count of Int]}
typealias Handler=@MainActor (borrowing Data)throws(Failure)->()
protocol Source<Item>{associatedtype Item:Sendable
func next()->Item?}
extension Array where Element==Int{}
@attached(member,names:named(init)) macro Model()=#externalMacro(module:"M",type:"T")
"##,
        r##"func pack<each T: View>(_ value: repeat each T) -> (repeat each T) where repeat each T: Equatable {
  (repeat each value)
}
func make() -> some View & Sendable { EmptyView() }
let erased: any Collection<Int> = [1]
struct Vector<let count: Int> { var items: [count of Int] }
typealias Handler = @MainActor (borrowing Data) throws(Failure) -> ()
protocol Source<Item> {
  associatedtype Item: Sendable
  func next() -> Item?
}
extension Array where Element == Int {}
@attached(member, names: named(init)) macro Model() = #externalMacro(module: "M", type: "T")
"##,
    );
}

#[test]
fn conditional_code_is_indented() {
    formats(
        r##"import Foundation
#if os(iOS)&&DEBUG
import UIKit
#elseif canImport(AppKit)
import AppKit
#else
let x=1
#endif
prefix operator +++
infix operator <>:AdditionPrecedence
precedencegroup Pipe{associativity:left
higherThan:Other}
struct A:View{var body:some View{
Text("a")
#if os(iOS)
.padding(  )
#endif
.bold()}}
@available(iOS 17,macOS 14,*) func g(){if #available(iOS 18,*){}}
"##,
        r##"import Foundation
#if os(iOS) && DEBUG
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#else
  let x = 1
#endif
prefix operator +++
infix operator <> : AdditionPrecedence
precedencegroup Pipe {
  associativity: left
  higherThan: Other
}
struct A: View {
  var body: some View {
    Text("a")
      #if os(iOS)
        .padding()
      #endif
      .bold()
  }
}
@available(iOS 17, macOS 14, *) func g() { if #available(iOS 18, *) {} }
"##,
    );
}

#[test]
fn multiline_strings_keep_their_value() {
    formats(
        r##"func f(){
print("""
        one
          two \(name)
        three
        """)
let text="""
a

  b \
c
"""
return """
  x
  """
}
"##,
        r##"func f() {
  print(
    """
    one
      two \(name)
    three
    """)
  let text = """
    a

      b \
    c
    """
  return """
    x
    """
}
"##,
    );
}

#[test]
fn a_call_that_is_the_only_argument_shares_its_brackets() {
    let source = "let image = make(\n  Image(\n    width: width,\n    height: 2\n  ))\n";
    formats(
        source,
        "let image = make(Image(\n  width: width,\n  height: 2\n))\n",
    );
    formats(
        "view\n  .fill(\n    Image(\n      width: width,\n      height: 2\n    )\n  )\n  .show()\n",
        "view\n  .fill(Image(\n    width: width,\n    height: 2\n  ))\n  .show()\n",
    );
    let style = Style {
        hug: false,
        ..Style::default()
    };
    assert_eq!(format_styled("a.swift", source, style).unwrap(), source);
}

#[test]
fn collections_get_a_comma_after_the_last_line_only() {
    formats(
        "let a = [\n  1,\n  2\n]\nlet b = [1, 2,]\nlet c = [\n  1\n]\n",
        "let a = [\n  1,\n  2,\n]\nlet b = [1, 2]\nlet c = [\n  1\n]\n",
    );
}

#[test]
fn the_indentation_and_the_line_width_can_be_set() {
    let style = Style {
        indent_width: Some(4),
        line_width: 40,
        ..Style::default()
    };
    assert_eq!(
        format_styled(
            "a.swift",
            "func f() { run(first: 1, second: 2, third: 3) }\n",
            style
        )
        .unwrap(),
        "func f() {\n    run(first: 1, second: 2, third: 3)\n}\n"
    );
}
