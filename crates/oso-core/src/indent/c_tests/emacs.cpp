// A fixture for oso's C++ indentation rules, written for the purpose.
#include <vector>
#define SQUARE(x)                               \
  ((x) * (x))

namespace shapes {
/* A block comment
   whose text lines up with its first line. */
/*
 * A comment of stars.
 */
  template <typename T,
            typename U>
  struct Pair {
    T first;
    U second;
  };

  class Grid : public Base,
               public Other
  {
  public:
    Grid(int width, int height)
      : width_(width)
      , height_(height)
      {
      }

    int area() const {
      return width_ * height_;
    }

    Grid& operator=(const Grid& other) {
      width_ = other.width_;
      return *this;
    }

    auto size() const -> int
      {
        return width_;
      }

  private:
    int width_;
    int height_;
  };

  enum class Color {
    red,
    green,
  };
}

extern "C" {
  int c_side(void);
}

static const char* names[] = {
  "a",
  "b",
};

int
main(int argc, char** argv)
{
  std::vector<int> v = {1, 2,
                        3};
  int total = add(argc,
                  argc + 1);
  long long result =
    compute(total);
  std::cout << "total: " << total
            << "\n";
  int sign = total > 0
    ? 1
    : -1;
  auto squared = [&](int x) {
    return x * x;
  };
  v.push_back({
      1,
    });
  for (int i = 0; i < argc; i++)
    if (i % 2 == 0)
      total += i;
    else
      total -= i;
  if (argc > 1)
  {
    total = 0;
  }
  else if (argc > 2) {
    total = 1;
  } else {
    total = 2;
  }
  while (total > 0)
    total--;
  do
    total++;
  while (total < 3);
  do {
    total--;
  } while (total > 0);
  switch (argc) {
  case 1:
    total = 1;
    break;
  case 2: {
    total = 2;
    break;
  }
  default:
    break;
  }
  try {
    total = squared(total);
  } catch (const std::exception& e) {
    total = 0;
  }
  const char* text = R"(raw
  text stays)";
  if (total)
    goto done;
done:
  return v.size()
    .max();
}
