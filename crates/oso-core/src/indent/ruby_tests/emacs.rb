# Ruby as GNU Emacs 32's ruby-mode indents it with its defaults (ADR 0215): written flush
# left, then indented with `emacs --batch -Q FILE --eval '(indent-region (point-min)
# (point-max))'` and indent-tabs-mode nil. The rules must reindent it to itself.
foo(a,
    b
   )
foo(a, bar(
      1
    ))
x = { a: 1,
      b: 2 }
x = foo(
  a
).bar
foo(a,
    b) do |x|
  x
end
foo(bar.map do |x|
      x
    end)
if foo(
     a
   )
  b
end
return foo(
         1
       )
x = [
  [1,
   2],
  [
    3
  ]
]
foo.bar(1)
  .baz
x = a.b
      .c
puts a +
     b
puts(a +
     b)
x = y &&
    z ||
    w
foo = bar
        .baz { |q|
  q
}
        .qux
a, b = gets
         .split
until x
  y
end
foo :a,
    :b do
  c
end
x = 1 +
    2
y = 3
foo(<<~A, 1)
  t
A
z = 1
if a
  b
elsif c
  d
else
  e
end
unless a
  b
end
case
when a
  b
end
module M
  class C
    def f
    end
  end
end
x = [1,
     2
    ]
puts a.map { |x|
  x * 2
}.join(' ')
puts (1..n).map do |i|
  i
end
if x.any? { |y|
     y
   }
  z
end
puts foo(
       1
     )
x = foo a,
        b
foo.bar a,
        b
p [
  1
]
case x
when 1,
     2
  y
end
if a
  b
elsif c &&
      d
  e
end
while a &&
      b
  c
end
x = foo(a) do
  b
end
foo.each do |a, (b, c)|
  d
end
x = a ? b : c
y = 1
h = { 'a' => 1,
      'b' => 2 }
s = "a#{b}c"
t = 1
def foo(a, b = 1, *c, d:, e: 2, **f, &g)
  h
end
def x?; end
def y!
end
def ==(o)
  o
end
def <=>(o)
  o
end
def self.z
end
def a=(v)
  v
end
def b() = 1
def c = 2
d = 3
k = :end
m = a.end
n = { if: 1, end: 2 }
q = 1
foo(:if, :unless)
r = ?a
v = x ?a :b
w = 1
foo(
  a +
  b,
  c
)
x = [
  1 +
  2
]
x = a ?
      b : c
y = 1
foo(a: 1,
    b: x +
    y)
x =
  foo
y = 1
if a
     .b
  c
end
foo.
  bar
z = 1
foo a do
  b
end
foo(a,
    b) +
  c
d = 1
N, K = gets.split.map(&:to_i)
A = gets.split.map(&:to_i)
ans = 0
(n - 1).downto(0) do |i|
  26.times do |j|
    res[i][j] = res[i + 1][j]
  end
  res[i][s[i].ord - 'a'.ord] = i
end
puts ans > 0 ? 'Yes' : 'No'
puts(ans ? 'Yes' : 'No')
memo = Hash.new { |h, k|
  h[k] = k * 2
}
dp = Array.new(n + 1) { Array.new(m + 1, 0) }
(1..n).each do |i|
  (1..m).each do |j|
    dp[i][j] = [dp[i - 1][j],
                dp[i][j - 1]].max
  end
end
def solve(n, a)
  return 0 if n.zero?
  a.each_with_index do |x, i|
    next if x.even?
    break unless x > 0
  end
  while n > 0
    n -= 1
  end
  until n.zero?
    n += 1
  end
  loop do
    break
  end
  x = a.sort.reverse
        .each_slice(2)
        .map(&:first)
        .sum
  x
end
str = <<~EOS
  hello
    world
EOS
sql = <<-SQL
  select
  SQL
raw = <<EOS
text
EOS
q = %w[a b c]
r = %i(x y)
t = %q{a {b} c}
u = /a\/b[\/]c/i
v = s =~ /^[a-z]+$/ ? 1 : 2
w = x / 2 / 3
c = ?a
d = s.count('#')
e = "a#{b + "c"}d"
f = 'it''s'
g = :sym
h = :"quoted sym"
i = { a: 1, 'b' => 2, c: :d }
=begin
this is
  a comment
=end
class Foo < Bar
  include Comparable
  attr_reader :a, :b
  def initialize(a, b)
    @a = a
    @b = b
  end
  def <=>(other)
    [a, b] <=> [other.a, other.b]
  end
  private
  def helper
    @@count += 1
    $stdout.puts $!
  end
end
module Util
  module_function
  def gcd(a, b)
    b.zero? ? a : gcd(b, a % b)
  end
end
case value
in Integer => n if n > 0
  :pos
in [x, *rest]
  :arr
in { name: String => name }
  :hash
else
  :other
end
begin
  risky
rescue ArgumentError, TypeError => e
  warn e
  retry
else
  ok
ensure
  cleanup
end
unless a
  b
else
  c
end
z = [1, 2, 3].map { |x| x * 2 }
      .select(&:even?)
y = if a then b else c end
foo(a, b) do |x|
  x
end.bar
lambda do |x|
  x
end
f = ->(x) { x + 1 }
g = lambda { |x|
  x
}
STDOUT.sync = true
$stdin.each_line do |line|
  puts line
end
total = a.sum do |x|
  x * 2
end
puts [
  1,
  2,
].sum
if x
  # comment inside
  y
end
# trailing comment
x =
  begin
    1
  end
y =
  if a
    b
  else
    c
  end
z =
  case a
  when 1
    2
  end
w =
  [1,
   2]
v =
  foo(
    1
  )
a, b,
c = d
foo a,
    b,
    c
u =
  foo.map do |x|
  x
end
t = 1
until versions.empty? ||
      versions.shift > 1 do
  history << versions.first
end
while a &&
      b do
  c
end
raise Error, "first part " \
             "second part"
message = "a" \
          "b"
next if !names.empty? &&
        names.none? { |n| n == 1 }
say "x" if
  verbose
def cert= value
  @cert = value
end
def reset
  x
end
return {
  a: 1,
}
@signer =
  Signer.new(
    key,
    chain
  )
x.each do
  |a, b|
  a + b
end
re = /
\A
(\w+)
/x
s = r =~ /a b/ ? 1 : 2
