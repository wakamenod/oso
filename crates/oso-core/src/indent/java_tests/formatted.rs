//! Tables of Java as the language server's formatter writes it at its default settings (ADR 0356):
//! reindenting moves none of their lines.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::fixed;

const STATEMENTS: &str = r##"package demo;

import java.util.*;

@Deprecated(since = "1", forRemoval = true)
public abstract class A<T>
        extends Base
        implements Runnable,
        Comparable<T> {
    private final int[] a = {
            1, 2,
            3
    };
    int[][] b = { { 1 },
            { 2 } };
    private final Map<String, Integer> m = new HashMap<>();
    int c = 1
            + 2 * 3;

    @Override
    @SuppressWarnings("x")
    public void run() {
        if (a == null
                && b != null
                || c > 1) {
            f();
        } else if (c == 2)
            f();
        else
            for (int i = 0; i < 2; i++)
                if (i == 1)
                    f();
                else
                    g(1);
        while (c > 1)
            c--;
        do
            c++;
        while (c < 1);
        f(1,
                2);
        f(
                1,
                g(
                        2,
                        3),
                4 +
                        5);
        list.stream()
                .map(x -> x + 1)
                .filter(x -> {
                    return x > 1;
                })
                .toList();
        return;
    }

    <U> U foo(int a,
            int b)
            throws Exception {
        Runnable r = () -> {
            f();
        };
        var o = new Object() {
            int x;
        };
        f(new Object() {
            int x;
        }, 2);
        f(1, () -> {
            f();
        },
                2);
        int d = list.stream()
                .map(x -> x
                        + 1)
                .count();
        String s = c > 1
                ? "a"
                : "b";
        try (var x = open();
                var y = open()) {
            f();
        } catch (A
                | B e) {
            f();
        } finally {
            f();
        }
        outer: for (var x : y) {
            continue outer;
        }
        switch (c) {
            case 1:
            case 2:
                f();
                break;
            case 3: {
                f();
            }
            default:
                f();
        }
        int e = switch (c) {
            case 1 -> 2;
            case 3,
                    4 -> {
                yield 2;
            }
            case 5 ->
                f(1,
                        2);
            default ->
                throw new X();
        };
        assert c > 1
                : "x";
        return foo(a)
                .bar();
    }

    abstract int bar(
            int a,
            int b);
}
"##;

const LAMBDAS: &str = r##"package demo;

import java.util.*;
import java.util.function.*;

@Entity
@Table(name = "a", indexes = {
        @Index(name = "x"),
        @Index(name = "y")
})
public sealed interface B permits B.Circle, B.Square {
    record Circle(double radius) implements B {
        Circle {
            if (radius < 0)
                throw new IllegalArgumentException(
                        "radius");
        }
    }

    record Square(
            @NotNull double side,
            String name) implements B {
    }

    default <T extends Comparable<T>> Optional<T> best(List<? extends T> all,
            Predicate<T> test) {
        return all.stream()
                .filter(x -> test.test(x)
                        && x != null)
                .map(x -> {
                    if (x == null) {
                        return null;
                    }
                    return x;
                })
                .reduce((a, b) -> a.compareTo(b) > 0
                        ? a
                        : b);
    }

    static double area(Object shape) {
        return switch (shape) {
            case Circle(double r) when r > 0 -> Math.PI
                    * r * r;
            case Square s -> {
                var side = s.side();
                yield side
                        * side;
            }
            case null, default -> throw new IllegalStateException("x"
                    + shape);
        };
    }

    Comparator<String> ORDER = new Comparator<>() {
        @Override
        public int compare(String a, String b) {
            return a.length() < b.length()
                    ? -1
                    : 1;
        }
    };

    Map<String, Function<Integer, Integer>> TABLE = Map.of(
            "a", x -> x + 1,
            "b", x -> {
                return x + 2;
            },
            "c", new Function<>() {
                public Integer apply(Integer x) {
                    return x;
                }
            });

    static void run(Runnable first, Runnable then) {
        CompletableFuture.supplyAsync(() -> {
            return 1;
        }).thenApply(x -> x)
                .thenAccept(x -> {
                    first.run();
                });
        run(() -> {
            first.run();
        }, () -> {
            then.run();
        });
        if (first == null) {
            return;
        } // done
        else {
            then.run();
        }
        for (Map.Entry<String, Integer> e : new HashMap<String, Integer>()
                .entrySet()) {
            if (e.getValue() > 1
                    || (e.getKey() != null
                            && e.getKey().isEmpty()))
                continue;
            // a comment
            int[] a = new int[] { 1,
                    2 };
            a[0] = a[1];
        }
        String text = """
                a {
                b
                """.formatted(1,
                2);
        synchronized (B.class) {
            label: while (true)
                break label;
        }
        do {
            then.run();
        } while (first != null
                && then != null);
        try {
            first.run();
        } catch (final IllegalStateException
                | IllegalArgumentException e) {
            throw e;
        }
        Object o = first != null
                ? new Object() {
                    int z;
                }
                : null;
        Supplier<Integer> s = () -> 1;
        boolean ok = !(first == null
                || then == null);
        long n = (long) 1;
    }
}
"##;

const TYPES: &str = r##"enum E {
    A(1,
            2),
    B {
        int f() {
            return 1;
        }
    },
    C;

    int x;
}

@interface N {
    String[] v() default {
            "a"
    };
}
"##;

#[test]
fn a_class_with_every_kind_of_statement() {
    fixed(STATEMENTS);
}

#[test]
fn lambdas_chains_records_and_patterns() {
    fixed(LAMBDAS);
}

#[test]
fn an_enum_and_an_annotation_type() {
    fixed(TYPES);
}
