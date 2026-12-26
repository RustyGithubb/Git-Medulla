#pragma once

#include "Internationalization/Text.h"

/** Textes dans les deux langues, comme dans le Hub. Seul le français est actif pour l'instant. */
constexpr bool bHubEnglish = false;

#define HUB_TEXT(Fr, En) (bHubEnglish ? FText::FromString(TEXT(En)) : FText::FromString(TEXT(Fr)))
