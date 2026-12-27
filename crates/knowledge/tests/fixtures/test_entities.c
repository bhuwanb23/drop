#include <stdio.h>
#include "local.h"

struct Point {
    int x;
    int y;
};

enum Color {
    RED,
    GREEN
};

typedef int Score;

static int counter;

const int LIMIT = 10;

int add(int a, int b) {
    /* BODY_MARKER_C */
    return a + b;
}

static int helper(void) {
    return add(1, 2);
}

int test_add(void) {
    return add(2, 2) == 4;
}
