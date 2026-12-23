//! Tables of Swift as `swift-format` writes it (ADR 0346), and some written by hand:
//! reindenting moves none of their lines.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::fixed;

#[test]
fn views_and_their_modifiers() {
    fixed(
        r###"import SwiftUI

struct ContentView: View {
    @State private var name = "a"
    @Environment(\.colorScheme)
    var scheme

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 8) {
                Text("Hello \(name.map { "\($0)" }.joined(separator: ", ")) {")
                    .font(.title)
                    // .bold()
                    .padding()
                Button {
                    save()
                } label: {
                    Label("Save", systemImage: "tray")
                }
                .buttonStyle(.bordered)
                .overlay(alignment: .top) {
                    Color.red
                        .opacity(0.5)
                }
                .disabled(name.isEmpty)
                if name.isEmpty {
                    EmptyView()
                } else if let first = name.first,
                    first == "a" {
                    Text("a")
                } else {
                    Text("b")
                }
                #if os(iOS)
                Text("phone")
                #else
                Text("mac")
                #endif
                ForEach(items, id: \.self) { item in
                    Row(item: item)
                }
            }
            .task {
                await load()
            }
        }
    }
}

"###,
    );
}

#[test]
fn statements_and_literals() {
    fixed(
        r###"class Controller: UIViewController,
    UITableViewDelegate {
    lazy var table: UITableView = {
        let view = UITableView()
        return view
    }()

    func tableView(_ tableView: UITableView,
                   numberOfRowsInSection section: Int) -> Int {
        guard let a = tableView.a,
            let b = tableView.b else {
            return 0
        }
        UIView.animate(withDuration: 0.3, animations: {
            self.alpha = 0
        }, completion: { _ in
            self.done()
        })
        NSLayoutConstraint.activate([
            a.topAnchor.constraint(equalTo: b.topAnchor),
            a.widthAnchor.constraint(equalToConstant: 3),
        ])
        let total = a.count
            + b.count
            - 1
        let pattern = /[/"{]+(\d)/
        let ratio = a / b / c
        let raw = #"a "{" \#(x) \(y"#
        let other = #/
            (?<a> "{ )
        /#
        let text = """
            {
              "a": \(1 + 2)
            }
            """
        switch section {
        case 0 where a > 1,
            1:
            return
        case let .some(x):
            let y = x
                .map { $0 }
                .filter {
                    $0 > 1
                }
            return y
        default:
            break
        }
        do {
            try run()
        } catch let error as Foo {
            print(error)
        } catch {
            throw error
        }
        repeat {
            next()
        } while a < b
        let kind = switch a {
        case 1: "one"
        default: "more"
        }
        let f: (Int) -> Int = { [weak self] x in
            .init(x)
        }
        return section == 0
            ? 1
            : 2
    }
}
"###,
    );
}

#[test]
fn declarations() {
    fixed(
        r###"struct Row {
    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.a == rhs.a
            && lhs.b == rhs.b
    }

    func load<T>(
        _ value: T
    ) async throws -> T
    where T: Codable {
        value!
        x = y as? Int
        foo?.bar()
        return value
    }
}

prefix operator +++
infix operator <>: AdditionPrecedence
extension Array: @retroactive Foo where Element == Int {
    subscript(i: Int, j: Int) -> Int {
        get { 1 }
        set {
            a = newValue
        }
    }
}
#Preview {
    ContentView()
}
"###,
    );
}

#[test]
fn heads_and_types_split_over_lines() {
    fixed(
        r###"func fetch<Element, Failure>(
    first: Element, second: Failure
) async throws -> Result<Element>
where Element: Hashable, Failure: Error & Sendable {
    return 1
}
struct Pair<
    First: Hashable, Second: Equatable
>: Sendable, Equatable { let x = 1 }
class Shelf: Base, Alpha,
    Beta, Gamma
{
    let x = 1
}
@available(iOS 15, *) @MainActor public final class Foo {
    var y: Int {
        get { 1 }
        set { x = newValue }
    }
}
enum E {
    case a, b
    indirect case c(E)
}
"###,
    );
}

#[test]
fn chains_after_values_and_closers() {
    fixed(
        r###"func f() {
    let v = collection.filter { $0.isGood }.map { $0.name }
        .joined(separator: ", ").trimmed()
    let w =
        base
        .appending("a")
        .appending("b")
    return try await things.first(where: {
        $0.identifier == wanted
    })?.property.method(argument: 1) ?? other
    if let a = value.property.someOther(where: { $0 == 1 })
        .another.property, let b = other
    {
        x()
    }
}
"###,
    );
}

#[test]
fn conditions_and_cases_split_over_lines() {
    fixed(
        r###"func f() {
    if case .some(let x) = call(argument: 1, second: 2),
        let y = optional
            .value,
        y.isTrue || x == y.count
    {
        x()
    } else if foo {
        y()
    }
    guard let a = value.property,
        let b = other, a.count == b.count
    else { return }
    guard
        a.isFirst || a.isSecond
            || a.isThird
    else {
        return
    }
    let r =
        if condition.isTrue && other.isTrue
            && third.isTrue
        { 1 } else { 2 }
    let kind =
        switch a {
        case .one: 1
        default: 2
        }
    switch value {
    case .one, .two,
        .three:
        x()
    case .four(let thing, let other)
    where thing.a == other.b: x()
    #if DEBUG
    case .five:
        return
    #endif
    @unknown default: break
    }
}
"###,
    );
}

#[test]
fn calls_and_values_split_over_lines() {
    fixed(
        r###"func f() {
    foo(a: 1, b: 2) { x in
        .success(x)
    } onError: { error in
        print(error)
    }
    foo(
        """
        abc
        """, b: 1)
    foo(
        """
        abc
        """
    )
    .bar()
    let total =
        arguments.count
        + arguments.lazy
            .filter { $0 }
            .count
    let d: [String: Int] = [
        "a": 1, "b": 2,
        "c": 3,
    ]
    object.property.another =
        other.method(argument: value).count + 1
    subscribe(
        to: publisher,
        handler: { value in
            print(value)
        })
    let score = Double(
        a
    )
        * 2
}
"###,
    );
}
