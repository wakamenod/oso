//! Tables of Dart as `dart format` writes it (ADR 0343): reindenting moves none of its lines.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::fixed;

#[test]
fn blocks_members_and_annotations() {
    fixed(
        r#"#!/usr/bin/env dart
library;

import 'dart:io';
import 'src/stub.dart'
    if (dart.library.io) 'src/io.dart'
    if (dart.library.js_interop) 'src/web.dart';
import 'src/names.dart'
    show Alpha, Beta
    hide
        Gamma,
        Delta;

/// A shelf.
@immutable
class Shelf<T extends Object> extends Base {
  static const int limit = 3;
  final List<T> items;

  @override
  @Deprecated('Use [other]')
  int get length => items.length;

  Future<void> fill(int count) async {
    for (var i = 0; i < count; i++) {
      if (i.isEven) {
        await add(i);
      } else if (i > 10) {
        break;
      } else {
        continue;
      }
    }
    try {
      close();
    } on StateError catch (e) {
      print(e);
    } finally {
      done = true;
    }
    do {
      count--;
    } while (count > 0);
  }

  void empty() {}

  Iterable<int> all() sync* {
    yield* items;
  }
}
"#,
    );
}

#[test]
fn bodies_without_braces() {
    fixed(
        r#"void f() {
  if (a)
    b();
  else
    c();
  for (final x in xs)
    print(x);
  while (a && b)
    if (c)
      d();
  e();
  if (a) return;
  g();
}
"#,
    );
}

#[test]
fn class_modifiers_clauses_and_extension_types() {
    fixed(
        r#"abstract interface class Reader {}

base mixin Counting on Reader {
  int count = 0;
}

sealed class Shape {}

abstract base class LongNamedWidget
    extends StatelessWidget
    with Themed, Sized
    implements
        Comparable<LongNamedWidget>,
        Diagnosable {
  const LongNamedWidget();
}

final class Box<
  T extends Object,
  U
>
    extends Holder<T> {
  int x = 0;
}

extension type const Id(int value) implements int {
  Id.parse(String text) : value = int.parse(text);
}

extension Names on List<String> {
  String get joined => join(', ');
}

mixin class Both {}

typedef Callback =
    void Function(int value);
"#,
    );
}

#[test]
fn enums_and_their_members() {
    fixed(
        r#"enum Color {
  red,
  green;

  Color get next => this == red
      ? green
      : red;
}

enum Planet
    with Orbiting
    implements Comparable<Planet> {
  earth(
    mass: 5.97e+24,
    radius: 6.37e6,
  ),
  mars(mass: 6.42e23, radius: 3.39e6);

  const Planet({required this.mass, required this.radius});

  final double mass;
}
"#,
    );
}

#[test]
fn constructors_and_their_initializers() {
    fixed(
        r#"class Point {
  Point(this.x, this.y)
    : assert(x > 0),
      length = sqrt(
        x * x + y * y,
      ),
      super();

  Point.named({
    required this.x,
    this.y = 0,
  }) : length = 1,
       name = 'point' {
    log(name);
  }

  Point.many(
    int x,
    int y,
  ) : this(x, y);

  Point.some(
    this.x, [
    this.y = 0,
    this.z,
  ]) : length = 2,
       super(
         key: null,
       );

  Point.one(int x) : x = x {
    log('one');
  }

  factory Point.of(int x) = Other;
}
"#,
    );
}

#[test]
fn argument_lists_collections_and_records() {
    fixed(
        r#"Widget build(BuildContext context) {
  final (int, String) pair = (
    1,
    'one',
  );
  final (:x, :y) = point;
  final types = <String, List<int>>{
    'a': [1, 2],
    for (final e in entries)
      e.key: e.value,
    if (c) ...{
      'b': [],
    } else ...{
      'c': [],
    },
  };
  return Scaffold(
    appBar: AppBar(title: const Text('Title')),
    body: ListView.builder(
      itemCount: items.length,
      itemBuilder: (context, index) {
        return ListTile(
          onTap: () => open(index),
          title: Text(items[index]),
        );
      },
    ),
    children: [
      if (wide)
        const Sidebar()
      else
        const Drawer(),
      ...more,
      for (final item in items) ...[
        Text(item),
        const Divider(),
      ],
    ],
  );
}

void main() {
  test('blocks as the last argument', () async {
    await run();
  }, timeout: long);
  setState(() {
    count++;
  });
  final map = Map<
    String,
    int
  >();
  list.addAll([
    1,
    2,
  ]);
}

void typed(
  int first, {
  required String name,
  void Function(int)? then,
}) {
  print(first);
}
"#,
    );
}

#[test]
fn chains_and_cascades() {
    fixed(
        r#"void f() {
  final names = people
      .where((p) => p.age > 18)
      .map((p) {
        return p.name;
      })
      .toList();
  final paint = Paint()
    ..color = Colors.red
    ..shader = gradient(
      a,
      b,
    )
    ..strokeWidth =
        2.0 +
        extra
    ..style = PaintingStyle.stroke;
  final long =
      people
          .first
          ?.name;
  list
    ..sort()
    ..forEach((x) {
      print(x);
    });
  await Future.wait([
    a(),
    b(),
  ]).then((_) {
    c();
  });
  foo(
    a: b
        .c()
        .d(),
    e: F()
      ..g = 1,
  );
}
"#,
    );
}

#[test]
fn operators_by_how_tightly_they_bind() {
    fixed(
        r#"bool f() {
  final total =
      first +
      second * third +
      fourth *
          fifth;
  if (a &&
      b &&
      c) {
    return true;
  }
  return a ||
      b &&
          c ==
              d ||
      e;
}

int g() =>
    first +
    second;

String h(bool a) => a
    ? 'yes'
    : call(
        'no',
      );

final kind = a
    ? b
          ? 1
          : 2
    : c
    ? 3
    : 4;

final value =
    condition
    ? one +
          two
    : three;

final name =
    maybe ??
    other ??
    'none';

final cast =
    something
        as Other;

var one = 1,
    two = 2,
    three = 3;
"#,
    );
}

#[test]
fn switches_patterns_and_guards() {
    fixed(
        r#"String f(Object o) {
  switch (o) {
    case 1:
    case 2:
      print('small');
      break;
    case int n when n > 10:
      print('big');
    case Point(x: 0, :final y)
        when y > 1 ||
            y < -1:
      return 'axis';
    case [var a, ..., var b]:
      if (a == b) {
        return 'ends';
      }
      // What follows a case's lines sits with them.
    default:
      print('other');
  }
  if (o
      case (int a, int b)
      when a < b) {
    return 'pair';
  }
  final text = switch (o) {
    // Small ones.
    0 || 1 => 'few',
    int _ ||
    double _ => 'number',
    String s when s.isEmpty => 'empty',
    String s
        when s.length > 100 &&
            s.startsWith('a') =>
      'long',
    Point(:final x) =>
      'point at '
          '$x',
    [_, ...] => call(
      1,
      2,
    ),
    _ => switch (o.hashCode) {
      0 => 'zero',
      _ => 'other',
    },
  };
  return text;
}
"#,
    );
}
