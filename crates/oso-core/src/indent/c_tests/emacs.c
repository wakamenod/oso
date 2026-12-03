/* A fixture for oso's C indentation rules, written for the purpose. */
struct point {
  int x;
  int y;
};

static struct point origin(void)
{
  struct point p = (struct point) {
    .x = 0,
    .y = 0,
  };
  return p;
}

int sum(const int* values,
        int count)
{
  int total = 0;
  for (int i = 0; i < count; i++) {
    total += values[i];
  }
  if (total < 0)
    return 0;
  return total;
}
